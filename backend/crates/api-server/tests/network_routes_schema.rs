//! Migration 0063 consolidated network backbone schema, source seeds, worker
//! catalog, grants, and gated research-source catalog tests.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server --test network_routes_schema -- --ignored`

use sqlx::PgPool;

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

const ALL_NEW_TABLES: &[&str] = &[
    "network_landing_points",
    "network_routes",
    "network_route_segments",
    "network_route_landings",
    "network_country_bandwidth",
    "network_performance_samples",
    "network_asns",
    "network_prefixes",
    "network_peering_edges",
    "network_routing_observations",
    "network_outage_events",
    "network_network_metrics",
    "network_ixp_traffic_samples",
    "network_coverage_units",
    "network_coverage_stats",
    "network_facility_energy",
    "network_facility_context",
    "network_entity_snapshots",
    "network_change_events",
    "network_trend_points",
    "network_watchlist",
    "network_curation_rules",
];

const ALL_NEW_SEQUENCES: &[&str] = &[
    "network_landing_points_id_seq",
    "network_routes_id_seq",
    "network_route_segments_id_seq",
    "network_country_bandwidth_id_seq",
    "network_performance_samples_id_seq",
    "network_asns_id_seq",
    "network_prefixes_id_seq",
    "network_peering_edges_id_seq",
    "network_routing_observations_id_seq",
    "network_outage_events_id_seq",
    "network_network_metrics_id_seq",
    "network_ixp_traffic_samples_id_seq",
    "network_coverage_units_id_seq",
    "network_coverage_stats_id_seq",
    "network_facility_energy_id_seq",
    "network_facility_context_id_seq",
    "network_entity_snapshots_id_seq",
    "network_change_events_id_seq",
    "network_trend_points_id_seq",
    "network_watchlist_id_seq",
    "network_curation_rules_id_seq",
];

const RF_API_WRITABLE_TABLES: &[&str] = &["network_watchlist", "network_curation_rules"];
const RF_API_WRITABLE_SEQUENCES: &[&str] =
    &["network_watchlist_id_seq", "network_curation_rules_id_seq"];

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

const APPROVED_ENABLED_W7: &[&str] = &[
    "OSM",
    "EMODNET_HA",
    "WIKIDATA",
    "WORLD_BANK_BANDWIDTH",
    "ITU_DATAHUB_BANDWIDTH",
    "MLAB_NDT",
    "OOKLA_OPEN",
    "HELCOM_CABLES",
    "PCH_IXP_DIRECTORY",
    "OONI",
    "RTR_BROADBAND_ATLAS",
    "ANACOM_COVERAGE",
    "WRI_POWER_PLANTS",
    "CLOUDFLARE_RADAR",
    "ROUTEVIEWS",
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "WRI_AQUEDUCT",
    "GLOBAL_SOLAR_ATLAS",
    "GLOBAL_WIND_ATLAS",
];

const PENDING_W7: &[&str] = &[
    "OPEN_FIBRE_DATA",
    "RIPE_RIS",
    "RIPESTAT",
    "IODA",
    "IXP_TRAFFIC_OPTIONAL",
    "EU_EED_DC_REPORTING",
];

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_backbone_sequences_have_restricted_privileges(pool: PgPool) {
    let denied_roles = [
        "rf_ingestor",
        "rf_live",
        "rf_watchdog",
        "rf_maint",
        "rf_bts_matcher",
    ];
    for sequence in ALL_NEW_SEQUENCES {
        let qualified = format!("public.{sequence}");
        let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
            .bind(&qualified)
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|error| panic!("inspect sequence {qualified}: {error}"));
        assert!(exists.is_some(), "missing sequence {qualified}");

        let api_exception = RF_API_WRITABLE_SEQUENCES.contains(sequence);
        for privilege in ["USAGE", "SELECT", "UPDATE"] {
            let api: bool =
                sqlx::query_scalar("SELECT has_sequence_privilege('rf_api', $1::text, $2::text)")
                    .bind(&qualified)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .expect("inspect rf_api sequence privilege");
            if api_exception && privilege == "USAGE" {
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
async fn network_backbone_grant_matrix_is_read_only_except_user_tables(pool: PgPool) {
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
    for table in ALL_NEW_TABLES {
        let qualified = format!("public.{table}");
        let writable = RF_API_WRITABLE_TABLES.contains(table);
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
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_seeds_cover_open_pending_and_restored_research_catalogs(pool: PgPool) {
    for key in APPROVED_ENABLED_W7 {
        let row: (String, bool, String, bool) = sqlx::query_as(
            "SELECT license_status, enabled, license_status, consent_required
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing source seed {key}: {error}"));
        assert_eq!(row.0, "approved", "{key} must be approved");
        assert!(row.1, "{key} must be enabled");
        assert!(!row.3, "{key} must not require consent");
    }

    let open_fibre: (String, bool, bool) = sqlx::query_as(
        "SELECT license_status, enabled, consent_required FROM source_catalog
         WHERE key = 'OPEN_FIBRE_DATA'",
    )
    .fetch_one(&pool)
    .await
    .expect("OPEN_FIBRE_DATA seed");
    assert_eq!(open_fibre, ("pending".to_string(), false, false));

    for key in ["RIPE_RIS", "RIPESTAT", "EU_EED_DC_REPORTING"] {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing pending source {key}: {error}"));
        assert_eq!(
            row,
            ("pending".to_string(), false, false),
            "{key} must be pending+disabled without consent"
        );
    }

    for key in ["IODA", "IXP_TRAFFIC_OPTIONAL"] {
        let row: (String, bool, bool) = sqlx::query_as(
            "SELECT license_status, enabled, consent_required FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing consent source {key}: {error}"));
        assert_eq!(
            row,
            ("pending".to_string(), false, true),
            "{key} must be pending+disabled with consent_required=true"
        );
    }

    let opencellid: Vec<(String, bool, String)> = sqlx::query_as(
        "SELECT key, enabled, license_status FROM source_catalog WHERE key = 'OPENCELLID'",
    )
    .fetch_all(&pool)
    .await
    .expect("read OPENCELLID seed");
    assert_eq!(opencellid.len(), 1, "OPENCELLID must not be duplicated");
    assert!(opencellid[0].1);
    assert_eq!(opencellid[0].2, "approved");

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

    let mut restored_keys: Vec<&str> = Vec::new();
    restored_keys.extend_from_slice(RESTORED_APPROVED_DISABLED);
    restored_keys.extend_from_slice(RESTORED_PENDING_DISABLED);
    restored_keys.extend_from_slice(RESTORED_PENDING_CONSENT);
    assert_eq!(restored_keys.len(), 39);

    for key in RESTORED_APPROVED_DISABLED
        .iter()
        .chain(RESTORED_PENDING_DISABLED.iter())
        .chain(RESTORED_PENDING_CONSENT.iter())
    {
        let meta: (String, String, String, String) = sqlx::query_as(
            "SELECT COALESCE(license, ''), COALESCE(attribution, ''),
                    COALESCE(terms_url, ''), COALESCE(privacy_review, '')
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .expect("read source metadata");
        assert!(!meta.0.trim().is_empty(), "{key} license must not be empty");
        assert!(
            !meta.1.trim().is_empty(),
            "{key} attribution must not be empty"
        );
        assert!(
            !meta.2.trim().is_empty(),
            "{key} terms_url must not be empty"
        );
        assert!(
            !meta.3.trim().is_empty(),
            "{key} privacy_review must not be empty"
        );
        let workers: i64 =
            sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count workers for restored source");
        assert_eq!(workers, 0, "{key} must not have a worker seed");
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count import runs for restored source");
        assert_eq!(runs, 0, "{key} must not have import runs");
    }

    for key in PENDING_W7
        .iter()
        .chain(RESTORED_APPROVED_DISABLED.iter())
        .chain(RESTORED_PENDING_DISABLED.iter())
        .chain(RESTORED_PENDING_CONSENT.iter())
    {
        for table in ALL_NEW_TABLES {
            let columns: i64 = sqlx::query_scalar(
                "SELECT count(*)
                 FROM information_schema.columns
                 WHERE table_schema = 'public' AND table_name = $1
                   AND column_name = 'source_key'",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .expect("inspect source_key column");
            if columns == 0 {
                continue;
            }
            let query = format!("SELECT count(*) FROM {table} WHERE source_key = $1");
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap_or_else(|error| panic!("count {table} for {key}: {error}"));
            assert_eq!(count, 0, "{key} must have no data in {table}");
        }
    }

    let all_network: i64 =
        sqlx::query_scalar("SELECT count(*) FROM source_catalog WHERE category = 'NETWORK_INFRA'")
            .fetch_one(&pool)
            .await
            .expect("count NETWORK_INFRA sources");
    assert_eq!(
        all_network, 67,
        "NETWORK_INFRA source catalog must match migrations 0063/0069"
    );

    let invalid_approved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_catalog
         WHERE category = 'NETWORK_INFRA'
           AND (COALESCE(btrim(license), '') = ''
                OR COALESCE(btrim(attribution), '') = ''
                OR COALESCE(btrim(terms_url), '') = ''
                OR COALESCE(btrim(privacy_review), '') = '')",
    )
    .fetch_one(&pool)
    .await
    .expect("count incomplete NETWORK_INFRA metadata");
    assert_eq!(invalid_approved, 0);

    let forbidden_consent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_catalog
         WHERE license_status = 'approved' AND consent_required",
    )
    .fetch_one(&pool)
    .await
    .expect("count approved consent-required sources");
    assert_eq!(forbidden_consent, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn source_metadata_freshness_and_existing_updates_match_contract(pool: PgPool) {
    let osm: (String, bool, String, String, i32, i32) = sqlx::query_as(
        "SELECT category, enabled, license_status, privacy_review,
                refresh_interval_secs, daily_budget
         FROM source_catalog WHERE key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .expect("OSM source");
    assert_eq!(osm.0, "GEOSPATIAL");
    assert!(osm.1);
    assert_eq!(osm.2, "approved");
    assert!(
        osm.3.contains("Selektywne tagi OSM"),
        "OSM privacy review must be appended"
    );
    assert_eq!(osm.4, 3600);
    assert_eq!(osm.5, 50);

    let emodnet: (String, bool, String, String, i32, i32) = sqlx::query_as(
        "SELECT category, enabled, license_status, privacy_review,
                refresh_interval_secs, daily_budget
         FROM source_catalog WHERE key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .expect("EMODNET_HA source");
    assert_eq!(emodnet.0, "MARITIME");
    assert!(emodnet.1);
    assert_eq!(emodnet.2, "approved");
    assert!(
        emodnet.3.contains("Wybiórcze pola WFS warstw kablowych"),
        "EMODNET_HA privacy review must be appended"
    );
    assert_eq!(emodnet.4, 3600);
    assert_eq!(emodnet.5, 50);

    let expected: &[(&str, &str, &str, bool, bool, i32, i32, i32, &str)] = &[
        (
            "WORLD_BANK_BANDWIDTH",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "HIGH",
        ),
        (
            "ITU_DATAHUB_BANDWIDTH",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "HIGH",
        ),
        (
            "MLAB_NDT", "approved", "WEEKLY", true, false, 2592000, 1, 7776000, "MEDIUM",
        ),
        (
            "OOKLA_OPEN",
            "approved",
            "QUARTERLY",
            true,
            false,
            7776000,
            1,
            15552000,
            "MEDIUM",
        ),
        (
            "HELCOM_CABLES",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "PCH_IXP_DIRECTORY",
            "approved",
            "WEEKLY",
            true,
            false,
            604800,
            1,
            1209600,
            "MEDIUM",
        ),
        (
            "OONI", "approved", "MONTHLY", true, false, 2592000, 1, 3888000, "MEDIUM",
        ),
        (
            "RTR_BROADBAND_ATLAS",
            "approved",
            "QUARTERLY",
            true,
            false,
            7776000,
            1,
            15552000,
            "MEDIUM",
        ),
        (
            "ANACOM_COVERAGE",
            "approved",
            "QUARTERLY",
            true,
            false,
            7776000,
            1,
            15552000,
            "MEDIUM",
        ),
        (
            "WRI_POWER_PLANTS",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "CLOUDFLARE_RADAR",
            "approved",
            "DAILY",
            true,
            true,
            3600,
            12,
            172800,
            "MEDIUM",
        ),
        (
            "ROUTEVIEWS",
            "approved",
            "WEEKLY",
            true,
            false,
            3600,
            4,
            1209600,
            "MEDIUM",
        ),
        (
            "ARCEP_COVERAGE",
            "approved",
            "QUARTERLY",
            true,
            false,
            7776000,
            1,
            15552000,
            "MEDIUM",
        ),
        (
            "OFCOM_CONNECTED_NATIONS",
            "approved",
            "QUARTERLY",
            true,
            false,
            15552000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "WRI_AQUEDUCT",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "GLOBAL_SOLAR_ATLAS",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "GLOBAL_WIND_ATLAS",
            "approved",
            "YEARLY",
            true,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "RIPE_RIS", "pending", "WEEKLY", false, false, 3600, 4, 1209600, "MEDIUM",
        ),
        (
            "RIPESTAT", "pending", "DAILY", false, false, 3600, 1, 172800, "MEDIUM",
        ),
        (
            "IODA", "pending", "UNKNOWN", false, false, 86400, 1, 86400, "LOW",
        ),
        (
            "IXP_TRAFFIC_OPTIONAL",
            "pending",
            "UNKNOWN",
            false,
            true,
            86400,
            1,
            86400,
            "LOW",
        ),
        (
            "EU_EED_DC_REPORTING",
            "pending",
            "YEARLY",
            false,
            false,
            2592000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "OPEN_FIBRE_DATA",
            "pending",
            "UNKNOWN",
            false,
            false,
            2592000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "IT_AGCOM_COVERAGE",
            "approved",
            "QUARTERLY",
            false,
            false,
            7776000,
            1,
            15552000,
            "MEDIUM",
        ),
        (
            "FCC_FSS", "approved", "MONTHLY", false, false, 2592000, 1, 31536000, "MEDIUM",
        ),
        (
            "GLOBAL_ENERGY_MONITOR",
            "approved",
            "YEARLY",
            false,
            true,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "GREENCALCULUS_PUE_WUE",
            "approved",
            "YEARLY",
            false,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "EDF_DC_BENCHMARKS",
            "approved",
            "YEARLY",
            false,
            false,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "ENTSOE_TRANSPARENCY",
            "approved",
            "YEARLY",
            false,
            true,
            31536000,
            1,
            31536000,
            "MEDIUM",
        ),
        (
            "TELEGEOGRAPHY",
            "pending",
            "UNKNOWN",
            false,
            true,
            2592000,
            1,
            31536000,
            "MEDIUM",
        ),
    ];

    for (key, status, freshness, enabled, needs_key, refresh, budget, stale, confidence) in expected
    {
        let row: (String, bool, String, String, i32, i32, i32, String, String) = sqlx::query_as(
            "SELECT license_status, enabled, data_freshness, auth_mode,
                    refresh_interval_secs, daily_budget, stale_after_secs, confidence, key
             FROM source_catalog WHERE key = $1",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing source seed {key}: {error}"));
        assert_eq!(row.0, *status, "{key} license_status");
        assert_eq!(row.1, *enabled, "{key} enabled");
        assert_eq!(row.2, *freshness, "{key} data_freshness");
        assert_eq!(row.4, *refresh, "{key} refresh_interval_secs");
        assert_eq!(row.5, *budget, "{key} daily_budget");
        assert_eq!(row.6, *stale, "{key} stale_after_secs");
        assert_eq!(row.7, *confidence, "{key} confidence");
        assert_eq!(
            row.3 != "FREE_NO_KEY",
            *needs_key,
            "{key} auth_mode must reflect key requirement"
        );
    }

    let cloudflare: (String, String) = sqlx::query_as(
        "SELECT auth_mode, api_key_env FROM source_catalog WHERE key = 'CLOUDFLARE_RADAR'",
    )
    .fetch_one(&pool)
    .await
    .expect("CLOUDFLARE_RADAR auth");
    assert_eq!(cloudflare.0, "FREE_KEY");
    assert_eq!(cloudflare.1, "CLOUDFLARE_RADAR_API_TOKEN");

    let risk: (String, String, bool) = sqlx::query_as(
        "SELECT auth_mode, COALESCE(api_key_env, ''), key_free
         FROM source_catalog WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .fetch_one(&pool)
    .await
    .expect("IXP_TRAFFIC_OPTIONAL auth");
    assert_eq!(risk.0, "FREE_KEY");
    assert_eq!(risk.1, "IXP_TRAFFIC_API_TOKEN");
    assert!(!risk.2);

    let isoc: (String, String, bool) = sqlx::query_as(
        "SELECT auth_mode, COALESCE(api_key_env, ''), key_free
         FROM source_catalog WHERE key = 'ISOC_PULSE'",
    )
    .fetch_one(&pool)
    .await
    .expect("ISOC_PULSE auth");
    assert_eq!(isoc.0, "FREE_KEY");
    assert_eq!(isoc.1, "ISOC_PULSE_TOKEN");
    assert!(!isoc.2);

    let consent_empty: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_catalog
         WHERE key = ANY($1)
           AND (consent_reference IS NOT NULL OR consent_date IS NOT NULL)",
    )
    .bind(
        RESTORED_PENDING_CONSENT
            .iter()
            .chain(["IODA", "IXP_TRAFFIC_OPTIONAL"].iter())
            .map(|key| key.to_string())
            .collect::<Vec<_>>(),
    )
    .fetch_one(&pool)
    .await
    .expect("count consent references");
    assert_eq!(consent_empty, 0);

    for (key, freshness) in [
        ("WIKIDATA", "WEEKLY"),
        ("OPEN_FIBRE_DATA", "UNKNOWN"),
        ("WORLD_BANK_BANDWIDTH", "YEARLY"),
        ("ITU_DATAHUB_BANDWIDTH", "YEARLY"),
        ("MLAB_NDT", "WEEKLY"),
        ("OOKLA_OPEN", "QUARTERLY"),
        ("HELCOM_CABLES", "YEARLY"),
        ("PCH_IXP_DIRECTORY", "WEEKLY"),
        ("OONI", "MONTHLY"),
        ("RTR_BROADBAND_ATLAS", "QUARTERLY"),
        ("ANACOM_COVERAGE", "QUARTERLY"),
        ("WRI_POWER_PLANTS", "YEARLY"),
        ("ROUTEVIEWS", "WEEKLY"),
        ("RIPE_RIS", "WEEKLY"),
        ("RIPESTAT", "DAILY"),
        ("CLOUDFLARE_RADAR", "DAILY"),
        ("IODA", "UNKNOWN"),
        ("IXP_TRAFFIC_OPTIONAL", "UNKNOWN"),
        ("ARCEP_COVERAGE", "QUARTERLY"),
        ("OFCOM_CONNECTED_NATIONS", "QUARTERLY"),
        ("WRI_AQUEDUCT", "YEARLY"),
        ("GLOBAL_SOLAR_ATLAS", "YEARLY"),
        ("GLOBAL_WIND_ATLAS", "YEARLY"),
        ("EU_EED_DC_REPORTING", "YEARLY"),
        ("IT_AGCOM_COVERAGE", "QUARTERLY"),
        ("FCC_FSS", "MONTHLY"),
        ("GLOBAL_ENERGY_MONITOR", "YEARLY"),
        ("GREENCALCULUS_PUE_WUE", "YEARLY"),
        ("EDF_DC_BENCHMARKS", "YEARLY"),
        ("ENTSOE_TRANSPARENCY", "YEARLY"),
    ] {
        let stored: Option<String> =
            sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = $1")
                .bind(key)
                .fetch_optional(&pool)
                .await
                .expect("read source_freshness");
        assert_eq!(
            stored.as_deref(),
            Some(freshness),
            "freshness row for {key}"
        );
    }
    let unknown_restored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key = ANY($1) AND data_freshness = 'UNKNOWN'",
    )
    .bind(
        [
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
            "OSPAR_ODIMS",
            "ICES_DATA",
            "UNEP_MAP",
            "FCC_SUBMARINE_LANDING_LICENSES",
            "MARINE_REGIONS",
            "NATURAL_EARTH",
        ]
        .iter()
        .map(|key| key.to_string())
        .collect::<Vec<_>>(),
    )
    .fetch_one(&pool)
    .await
    .expect("count UNKNOWN restored freshness");
    assert_eq!(unknown_restored, 33);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_catalog_seeds_match_contract(pool: PgPool) {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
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
    )> = sqlx::query_as(
        "SELECT worker, source_key, category, data_category, worker_kind,
                fetch_mode, deployment_kind, health_mode, endpoint, schedule,
                priority, enabled, needs_network, needs_secrets,
                secret_env_prefix, retention_days
         FROM worker_catalog
         WHERE worker IN (
             'osm-network-routes', 'emodnet-ha-cables', 'worldbank-bandwidth',
             'cloudflare-radar', 'network-history-snapshot'
         )
         ORDER BY worker",
    )
    .fetch_all(&pool)
    .await
    .expect("read W7 worker seeds");
    assert_eq!(rows.len(), 5);

    let by_worker = |worker_name: &str| {
        rows.iter()
            .find(|row| row.0 == worker_name)
            .unwrap_or_else(|| panic!("missing worker {worker_name}"))
    };

    let osm = by_worker("osm-network-routes");
    assert_eq!(osm.1.as_deref(), Some("OSM"));
    assert_eq!(osm.2, "NETWORK_INFRA");
    assert_eq!(osm.3, "NETWORK_ROUTES");
    assert_eq!(osm.4, "FETCH_SYNC");
    assert_eq!(osm.5, "HTTP_POST");
    assert_eq!(osm.6, "service");
    assert_eq!(osm.7, "interval");
    assert_eq!(
        osm.8.as_deref(),
        Some("https://overpass-api.de/api/interpreter")
    );
    assert_eq!(osm.9, "604800s");
    assert_eq!(osm.10, 70);
    assert!(osm.11 && osm.12 && !osm.13);
    assert_eq!(osm.14, None);
    assert_eq!(osm.15, Some(3650));

    let emodnet = by_worker("emodnet-ha-cables");
    assert_eq!(emodnet.1.as_deref(), Some("EMODNET_HA"));
    assert_eq!(emodnet.3, "SUBMARINE_CABLES");
    assert_eq!(emodnet.5, "HTTP_JSON");
    assert_eq!(
        emodnet.8.as_deref(),
        Some("https://ows.emodnet-humanactivities.eu/wfs")
    );
    assert_eq!(emodnet.9, "604800s");
    assert_eq!(emodnet.10, 71);
    assert!(emodnet.11 && emodnet.12 && !emodnet.13);
    assert_eq!(emodnet.15, Some(3650));

    let wb = by_worker("worldbank-bandwidth");
    assert_eq!(wb.1.as_deref(), Some("WORLD_BANK_BANDWIDTH"));
    assert_eq!(wb.3, "ANALYTICS");
    assert_eq!(wb.5, "HTTP_JSON");
    assert_eq!(wb.8.as_deref(), Some("https://api.worldbank.org/v2"));
    assert_eq!(wb.9, "604800s");
    assert_eq!(wb.10, 75);
    assert!(!wb.11 && wb.12 && !wb.13);
    assert_eq!(wb.15, Some(3650));

    let radar = by_worker("cloudflare-radar");
    assert_eq!(radar.1.as_deref(), Some("CLOUDFLARE_RADAR"));
    assert_eq!(radar.3, "ANALYTICS");
    assert_eq!(radar.5, "HTTP_JSON");
    assert_eq!(
        radar.8.as_deref(),
        Some("https://api.cloudflare.com/client/v4/radar")
    );
    assert_eq!(radar.9, "86400s");
    assert_eq!(radar.10, 72);
    assert!(radar.11 && radar.12 && radar.13);
    assert_eq!(radar.14.as_deref(), Some("CLOUDFLARE_RADAR"));
    assert_eq!(radar.15, Some(730));

    let history = by_worker("network-history-snapshot");
    assert_eq!(history.1, None);
    assert_eq!(history.2, "NETWORK_INFRA");
    assert_eq!(history.3, "ANALYTICS");
    assert_eq!(history.4, "FETCH_SYNC");
    assert_eq!(history.5, "DATABASE");
    assert_eq!(history.6, "service");
    assert_eq!(history.7, "interval");
    assert_eq!(history.8, None);
    assert_eq!(history.9, "86400s");
    assert_eq!(history.10, 73);
    assert!(history.11 && !history.12 && !history.13);
    assert_eq!(history.14, None);
    assert_eq!(history.15, Some(3650));

    for key in RESTORED_APPROVED_DISABLED
        .iter()
        .chain(RESTORED_PENDING_DISABLED.iter())
        .chain(RESTORED_PENDING_CONSENT.iter())
        .chain(PENDING_W7.iter())
        .chain(["MLAB_NDT", "OOKLA_OPEN", "ITU_DATAHUB_BANDWIDTH"].iter())
    {
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .expect("count workers for gated/offline source");
        assert_eq!(count, 0, "{key} must not have a worker seed");
    }

    let network_workers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM worker_catalog WHERE category = 'NETWORK_INFRA'")
            .fetch_one(&pool)
            .await
            .expect("count NETWORK_INFRA workers");
    assert_eq!(
        network_workers, 7,
        "W7 adds exactly five NETWORK_INFRA workers on top of the two W6 workers"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn tables_columns_geometry_and_forbidden_columns_match_contract(pool: PgPool) {
    for table in ALL_NEW_TABLES {
        let exists: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
            .bind(format!("public.{table}"))
            .fetch_one(&pool)
            .await
            .expect("inspect table existence");
        assert!(exists.is_some(), "missing table {table}");
    }

    let route_columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_routes'
           AND column_name IN (
               'owners', 'capacity_gbps', 'fiber_pairs', 'length_km',
               'rfs_year', 'confidence'
           )
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("inspect network_routes columns");
    assert_eq!(
        route_columns,
        vec![
            "capacity_gbps",
            "confidence",
            "fiber_pairs",
            "length_km",
            "owners",
            "rfs_year"
        ]
    );

    for table in ALL_NEW_TABLES {
        let forbidden: Vec<String> = sqlx::query_scalar(
            "SELECT column_name
             FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND (column_name IN (
                   'raw', 'email', 'phone', 'contact', 'contact_email',
                   'contact_phone', 'peer_ip', 'peer_address', 'next_hop',
                   'ip', 'ipaddr4', 'ipaddr6', 'address', 'address1',
                   'postcode', 'latitude', 'longitude', 'operator_customer'
               ) OR column_name LIKE 'contact_%' OR column_name LIKE 'address%'
                 OR column_name LIKE 'postcode%')",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .expect("inspect forbidden columns");
        assert!(
            forbidden.is_empty(),
            "{table} must not expose contact/raw/address columns: {forbidden:?}"
        );
    }

    let has_column = |table: &'static str, column: &'static str| {
        let pool = pool.clone();
        async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM information_schema.columns
                 WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2",
            )
            .bind(table)
            .bind(column)
            .fetch_one(&pool)
            .await
            .expect("inspect column");
            count > 0
        }
    };
    assert!(has_column("network_routing_observations", "collector").await);
    assert!(has_column("network_routing_observations", "peer_asn").await);
    assert!(!has_column("network_routing_observations", "peer_ip").await);

    let geom: Option<i64> = sqlx::query_scalar(
        "SELECT srid::bigint
         FROM geometry_columns
         WHERE f_table_schema = 'public'
           AND f_table_name = 'network_route_segments'
           AND f_geometry_column = 'geom'
           AND upper(type) = 'LINESTRING'",
    )
    .fetch_optional(&pool)
    .await
    .expect("inspect segment geometry");
    assert_eq!(geom, Some(4326));

    let coverage_geom: Option<i64> = sqlx::query_scalar(
        "SELECT srid::bigint
         FROM geometry_columns
         WHERE f_table_schema = 'public'
           AND f_table_name = 'network_coverage_units'
           AND f_geometry_column = 'geom'
           AND upper(type) = 'MULTIPOLYGON'",
    )
    .fetch_optional(&pool)
    .await
    .expect("inspect coverage geometry");
    assert_eq!(coverage_geom, Some(4326));

    let landing_geog: Option<i64> = sqlx::query_scalar(
        "SELECT srid::bigint
         FROM geography_columns
         WHERE f_table_schema = 'public'
           AND f_table_name = 'network_landing_points'
           AND f_geography_column = 'location'
           AND type = 'Point'",
    )
    .fetch_optional(&pool)
    .await
    .expect("inspect landing geography");
    assert_eq!(landing_geog, Some(4326));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn route_landing_and_segment_constraints_are_enforced(pool: PgPool) {
    let route_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
             confidence
         ) VALUES (
             'OSM', 'route:1', 'Test Route One', 'test route one',
             'TERRESTRIAL_FIBER', 'ACTIVE', true, ARRAY['Orange Polska'],
             120.50, 400.00, 24, 2024, 'HIGH'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid route");
    let stored: (String, bool, i16, String) = sqlx::query_as(
        "SELECT name, cross_border, fiber_pairs, confidence
         FROM network_routes WHERE id = $1",
    )
    .bind(route_id)
    .fetch_one(&pool)
    .await
    .expect("read route");
    assert_eq!(
        stored,
        ("Test Route One".to_string(), true, 24, "HIGH".to_string())
    );

    assert_check_violation(
        &pool,
        "owners with email",
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             owners, confidence
         ) VALUES (
             'OSM', 'route:owners-email', 'Bad Owners', 'bad owners',
             'TERRESTRIAL_FIBER', 'ACTIVE', ARRAY['a@b.pl'], 'LOW'
         )",
        &["network_routes_owners_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "owners > 20",
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             owners, confidence
         ) VALUES (
             'OSM', 'route:owners-many', 'Bad Owners Many', 'bad owners many',
             'TERRESTRIAL_FIBER', 'ACTIVE',
             ARRAY['o1','o2','o3','o4','o5','o6','o7','o8','o9','o10',
                   'o11','o12','o13','o14','o15','o16','o17','o18','o19',
                   'o20','o21'], 'LOW'
         )",
        &["network_routes_owners_chk"],
    )
    .await;

    let city_landing: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope, location_precision,
             status
         ) VALUES (
             'HELCOM_CABLES', 'landing:city', 'City Landing', 'PL', 'EUROPE', 'CITY',
             'ACTIVE'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert CITY landing without location");
    assert!(city_landing > 0);

    assert_check_violation(
        &pool,
        "EXACT_PUBLIC landing without location",
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope, location_precision,
             status
         ) VALUES (
             'HELCOM_CABLES', 'landing:exact-null', 'Exact Null', 'PL', 'EUROPE',
             'EXACT_PUBLIC', 'ACTIVE'
         )",
        &["network_landing_points_precision_geom_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "EUROPE landing without country",
        "INSERT INTO network_landing_points (
             source_key, external_id, name, scope, location_precision, status
         ) VALUES (
             'HELCOM_CABLES', 'landing:europe-none', 'Europe None', 'EUROPE', 'UNKNOWN',
             'ACTIVE'
         )",
        &["network_landing_points_scope_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "EUROPE landing with external country",
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             external_country_code, location_precision, status
         ) VALUES (
             'HELCOM_CABLES', 'landing:europe-external', 'Europe External', 'PL',
             'EUROPE', 'US', 'UNKNOWN', 'ACTIVE'
         )",
        &["network_landing_points_scope_chk"],
    )
    .await;

    let external_landing: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             external_country_code, external_country_name, location_precision, status
         ) VALUES (
             'HELCOM_CABLES', 'landing:external-us', 'US Landing', NULL, 'EXTERNAL',
             'US', 'United States', 'UNKNOWN', 'ACTIVE'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert EXTERNAL landing");
    assert!(external_landing > 0);

    assert_check_violation(
        &pool,
        "EXTERNAL landing with country_code",
        "INSERT INTO network_landing_points (
             source_key, external_id, name, country_code, scope,
             external_country_code, external_country_name, location_precision, status
         ) VALUES (
             'HELCOM_CABLES', 'landing:external-pl', 'External PL', 'PL', 'EXTERNAL',
             'US', 'United States', 'UNKNOWN', 'ACTIVE'
         )",
        &["network_landing_points_scope_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "EXTERNAL landing with blank name",
        "INSERT INTO network_landing_points (
             source_key, external_id, name, scope, external_country_code,
             external_country_name, location_precision, status
         ) VALUES (
             'HELCOM_CABLES', 'landing:external-blank', 'US Landing B', 'EXTERNAL',
             'US', '   ', 'UNKNOWN', 'ACTIVE'
         )",
        &["network_landing_points_scope_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_route_landings (route_id, landing_id, source_key, sequence)
         VALUES ($1, $2, 'HELCOM_CABLES', 1)",
    )
    .bind(route_id)
    .bind(city_landing)
    .execute(&pool)
    .await
    .expect("insert route landing link");

    sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id, to_landing_id,
             geometry_kind, is_approximate, geom, confidence
         ) VALUES (
             $1, 'OSM', 'segment:1', $2, $3, 'SOURCE_GEOMETRY', false,
             ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'HIGH'
         )",
    )
    .bind(route_id)
    .bind(city_landing)
    .bind(external_landing)
    .execute(&pool)
    .await
    .expect("insert valid segment");

    assert_check_violation(
        &pool,
        "is_approximate mismatch",
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id,
             geometry_kind, is_approximate, geom, confidence
         ) VALUES (
             1, 'OSM', 'segment:approx-bad', 1, 'SOURCE_GEOMETRY', true,
             ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
         )",
        &["network_route_segments_approx_chk"],
    )
    .await;
    // The unique constraint on NULL external_id uses NULLS NOT DISTINCT.
    sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id,
             geometry_kind, is_approximate, geom, confidence
         ) VALUES (
             $1, 'OSM', NULL, $2, 'STRAIGHT_APPROX', true,
             ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
         )",
    )
    .bind(route_id)
    .bind(city_landing)
    .execute(&pool)
    .await
    .expect("insert first NULL external segment");
    let duplicate = sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id,
             geometry_kind, is_approximate, geom, confidence
         ) VALUES (
             $1, 'OSM', NULL, $2, 'STRAIGHT_APPROX', true,
             ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
         )",
    )
    .bind(route_id)
    .bind(city_landing)
    .execute(&pool)
    .await
    .expect_err("duplicate NULL external_id segment must fail");
    assert_eq!(
        constraint_of(&duplicate),
        Some("network_route_segments_source_uq")
    );

    assert_check_violation(
        &pool,
        "segment without endpoints",
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, geometry_kind, is_approximate,
             geom, confidence
         ) VALUES (
             1, 'OSM', 'segment:no-endpoint', 'STRAIGHT_APPROX', true,
             ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
         )",
        &["network_route_segments_endpoint_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_country_bandwidth (
             country_code, year, indicator, value, unit, source_key
         ) VALUES ('PL', 2024, 'IT.NET.BNDW', 123.45, 'Mbps', 'WORLD_BANK_BANDWIDTH')",
    )
    .execute(&pool)
    .await
    .expect("insert valid bandwidth");

    assert_check_violation(
        &pool,
        "bandwidth wrong unit",
        "INSERT INTO network_country_bandwidth (
             country_code, year, indicator, value, unit, source_key
         ) VALUES ('PL', 2023, 'IT.NET.BNDW.PC', 50, 'Mbps', 'WORLD_BANK_BANDWIDTH')",
        &["network_country_bandwidth_unit_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "bandwidth year 1999",
        "INSERT INTO network_country_bandwidth (
             country_code, year, indicator, value, unit, source_key
         ) VALUES ('PL', 1999, 'IT.NET.BNDW', 50, 'Mbps', 'WORLD_BANK_BANDWIDTH')",
        &["network_country_bandwidth_year_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, network_kind, period_start, period_end,
             sample_count, median_download_mbps, operator_key
         ) VALUES (
             'MLAB_NDT', 'PL', 'FIXED', '2026-01-01', '2026-01-31', 100, 120.5, ''
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid performance sample");

    assert_check_violation(
        &pool,
        "performance sample_count 99",
        "INSERT INTO network_performance_samples (
             source_key, country_code, network_kind, period_start, period_end,
             sample_count, median_download_mbps, operator_key
         ) VALUES (
             'MLAB_NDT', 'PL', 'FIXED', '2026-02-01', '2026-02-28', 99, 120.5, ''
         )",
        &["network_performance_samples_sample_count_check"],
    )
    .await;

    assert_check_violation(
        &pool,
        "performance period inverted",
        "INSERT INTO network_performance_samples (
             source_key, country_code, network_kind, period_start, period_end,
             sample_count, median_download_mbps, operator_key
         ) VALUES (
             'MLAB_NDT', 'PL', 'FIXED', '2026-03-10', '2026-03-01', 100, 120.5, ''
         )",
        &["network_performance_samples_period_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "performance no metrics",
        "INSERT INTO network_performance_samples (
             source_key, country_code, network_kind, period_start, period_end,
             sample_count, operator_key
         ) VALUES (
             'MLAB_NDT', 'PL', 'FIXED', '2026-04-01', '2026-04-30', 100, ''
         )",
        &["network_performance_samples_metric_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "performance operator email",
        "INSERT INTO network_performance_samples (
             source_key, country_code, network_kind, period_start, period_end,
             sample_count, median_download_mbps, operator_key, operator_name
         ) VALUES (
             'MLAB_NDT', 'PL', 'FIXED', '2026-05-01', '2026-05-31', 100, 120.5,
             'op', 'a@b'
         )",
        &["network_performance_samples_operator_name_chk"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_schema_and_import_kind_values_are_enforced(pool: PgPool) {
    let asn_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, source_key
         ) VALUES (64500, 'Test ASN', 'test asn', 'PL', 'ROUTEVIEWS')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid ASN");
    let other_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, source_key
         ) VALUES (64501, 'Other ASN', 'other asn', 'DE', 'ROUTEVIEWS')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert second ASN");
    assert_ne!(asn_id, other_id);

    assert_check_violation(
        &pool,
        "ASN zero",
        "INSERT INTO network_asns (
             asn, name, normalized_name, source_key
         ) VALUES (0, 'Bad ASN', 'bad asn', 'ROUTEVIEWS')",
        &["network_asns_asn_chk", "network_asns_check"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status, source_key,
             observed_at
         ) VALUES (
             '198.51.100.0/24', 4, 64500, $1, 'VALID', 'ROUTEVIEWS', '2026-12-18'
         )",
    )
    .bind(asn_id)
    .execute(&pool)
    .await
    .expect("insert valid IPv4 prefix");

    assert_check_violation(
        &pool,
        "prefix family mismatch",
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, source_key, observed_at
         ) VALUES ('198.51.101.0/24', 6, 64500, 'ROUTEVIEWS', '2026-12-18')",
        &["network_prefixes_family_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, source_key, observed_at
         ) VALUES ('not-a-cidr', 4, 64500, 'ROUTEVIEWS', '2026-12-18')",
    )
    .execute(&pool)
    .await
    .expect_err("invalid CIDR must be rejected");

    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at,
             collectors_count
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
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key, observed_at
         ) VALUES (1, 1, 'PEER', 'ROUTEVIEWS', '2026-12-18')",
        &[
            "network_peering_edges_check",
            "network_peering_edges_self_chk",
        ],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path, origin_asn,
             observed_at
         ) VALUES (
             'ROUTEVIEWS', 'rrc00', 64500, '198.51.100.0/24', ARRAY[64500, 64501],
             64501, '2026-12-18T12:00:00Z'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid routing observation");

    assert_check_violation(
        &pool,
        "as_path > 64",
        &format!(
            "INSERT INTO network_routing_observations (
                 source_key, collector, peer_asn, prefix, as_path, observed_at
             ) VALUES (
                 'ROUTEVIEWS', 'rrc00', 64500, '198.51.100.0/24',
                 ARRAY[{}]::bigint[], '2026-12-18T13:00:00Z'
             )",
            vec!["64500"; 65].join(",")
        ),
        &["network_routing_observations_as_path_check"],
    )
    .await;

    for kind in [
        "CITIES",
        "BOUNDARIES",
        "FACILITIES",
        "ROUTES",
        "LANDINGS",
        "PERFORMANCE",
        "ROUTING",
        "METRICS",
        "COVERAGE",
        "ENERGY",
        "HISTORY",
        "CURATION",
    ] {
        let sql = format!(
            "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
             VALUES ('ROUTEVIEWS', '{kind}', 'kind-{kind}', 'RUNNING')"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("import_kind {kind} must be accepted: {error}"));
    }
    assert_check_violation(
        &pool,
        "import_kind X",
        "INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
         VALUES ('ROUTEVIEWS', 'X', 'bad-kind', 'RUNNING')",
        &["network_import_runs_import_kind_chk"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outages_metrics_and_ixp_traffic_constraints_are_enforced(pool: PgPool) {
    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, detected_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:1', 'Test outage', 'COUNTRY', 'PL',
             '2026-12-18T10:00:00Z'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid outage");

    assert_check_violation(
        &pool,
        "COUNTRY outage with ASN",
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, asn, detected_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:2', 'Bad outage', 'COUNTRY', 'PL', 64500,
             '2026-12-18T10:00:00Z'
         )",
        &["network_outage_events_entity_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "outage ended before started",
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, asn, started_at, ended_at,
             detected_at
         ) VALUES (
             'CLOUDFLARE_RADAR', 'outage:3', 'Bad dates', 'ASN', 64500,
             '2026-12-18T12:00:00Z', '2026-12-18T11:00:00Z', '2026-12-18T10:00:00Z'
         )",
        &["network_outage_events_ended_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_network_metrics (
             source_key, scope, entity_code, metric, period_start, period_end,
             value, unit
         ) VALUES (
             'OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
             '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1.5, 'percent'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid network metric");

    assert_check_violation(
        &pool,
        "network metric period inverted",
        "INSERT INTO network_network_metrics (
             source_key, scope, entity_code, metric, period_start, period_end,
             value, unit
         ) VALUES (
             'OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
             '2026-12-03T00:00:00Z', '2026-12-02T00:00:00Z', 1.5, 'percent'
         )",
        &["network_network_metrics_period_chk"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
             '2026-12-01', '2026-12-02', 123.456, 'PUBLIC_STATS'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid IXP traffic sample");

    assert_check_violation(
        &pool,
        "IXP traffic period inverted",
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
             '2026-12-03', '2026-12-02', 1, 'PUBLIC_STATS'
         )",
        &["network_ixp_traffic_samples_period_chk"],
    )
    .await;

    assert_check_violation(
        &pool,
        "IXP traffic negative",
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_external_id, metric, period_start, period_end,
             value, sample_kind
         ) VALUES (
             'PCH_IXP_DIRECTORY', 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
             '2026-12-01', '2026-12-02', -1, 'PUBLIC_STATS'
         )",
        &["network_ixp_traffic_samples_value_check"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_schema_constraints_are_enforced(pool: PgPool) {
    let unit_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, geom
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'FR-75056', 'Paris', 'LAU',
             ST_Multi(ST_GeomFromText(
                 'POLYGON((2.2 48.8, 2.5 48.8, 2.5 49.0, 2.2 49.0, 2.2 48.8))',
                 4326
             ))
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert valid coverage unit");
    assert!(unit_id > 0);

    let no_geom_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-75057', 'Paris 57', 'LAU')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert coverage unit without geometry");
    assert!(no_geom_id > 0);

    assert_check_violation(
        &pool,
        "coverage unit bad level",
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level
         ) VALUES ('ARCEP_COVERAGE', 'FR', 'FR-bad', 'Bad', 'X')",
        &["network_coverage_units_level_check"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type
         ) VALUES (
             $1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 75.5, 'percent',
             '2026-09-30', 'PREMISES'
         )",
    )
    .bind(unit_id)
    .execute(&pool)
    .await
    .expect("insert valid coverage stat");

    for (label, sql, expected) in [
        (
            "coverage stat bad technology",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'X', 'COVERAGE_PCT', 1, 'percent', '2026-09-30')",
            "network_coverage_stats_technology_check",
        ),
        (
            "coverage stat bad metric",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'X', 1, 'percent', '2026-09-30')",
            "network_coverage_stats_metric_check",
        ),
        (
            "coverage stat bad unit",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 1, 'X', '2026-09-30')",
            "network_coverage_stats_unit_check",
        ),
        (
            "coverage stat negative value",
            "INSERT INTO network_coverage_stats (
                 unit_id, source_key, technology, metric, value, unit, period_date
             ) VALUES (1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', -1, 'percent', '2026-09-30')",
            "network_coverage_stats_value_check",
        ),
    ] {
        assert_check_violation(&pool, label, sql, &[expected]).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn facility_energy_and_context_constraints_are_enforced(pool: PgPool) {
    let facility_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, facility_type, country_code,
             location_precision, status
         ) VALUES (
             'PEERINGDB', 'fac:energy-check', 'Energy Check Fac', 'DATACENTER',
             'PL', 'UNKNOWN', 'ACTIVE'
         )
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert facility");

    sqlx::query(
        "INSERT INTO network_facility_energy (
             facility_id, source_key, metric, value, unit, period_year,
             provenance, source_url
         ) VALUES (
             $1, 'WRI_POWER_PLANTS', 'PUE', 1.25, 'ratio', 2024, 'SOURCE',
             'https://example.test/disclosure'
         )",
    )
    .bind(facility_id)
    .execute(&pool)
    .await
    .expect("insert valid facility energy");

    for (label, sql, expected) in [
        (
            "PUE below 1",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'PUE', 0.9, 'ratio', 2023, 'SOURCE')"
            ),
            "network_facility_energy_pue_chk",
        ),
        (
            "energy negative value",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'IT_POWER_KW', -1, 'kW', 2023, 'SOURCE')"
            ),
            "network_facility_energy_value_check",
        ),
        (
            "energy year out of range",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance
                 ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'IT_POWER_KW', 10, 'kW', 1999, 'SOURCE')"
            ),
            "network_facility_energy_period_year_check",
        ),
        (
            "energy source_url with @",
            format!(
                "INSERT INTO network_facility_energy (
                     facility_id, source_key, metric, value, unit, period_year, provenance, source_url
                 ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'IT_POWER_KW', 10, 'kW', 2022, 'SOURCE', 'https://example.test/@bad')"
            ),
            "network_facility_energy_source_url_chk",
        ),
    ] {
        assert_check_violation(&pool, label, &sql, &[expected]).await;
    }

    sqlx::query(
        "INSERT INTO network_facility_context (
             facility_id, source_key, context_type, value, unit, period_year,
             provenance
         ) VALUES (
             $1, 'WRI_POWER_PLANTS', 'POWER_PLANT_PROXIMITY', 12.5, 'km', 2021,
             'DERIVED'
         )",
    )
    .bind(facility_id)
    .execute(&pool)
    .await
    .expect("insert valid facility context");

    assert_check_violation(
        &pool,
        "context year out of range",
        &format!(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, period_year, provenance
             ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'POWER_PLANT_PROXIMITY', 1, 'km', 2101, 'DERIVED')"
        ),
        &["network_facility_context_period_year_check"],
    )
    .await;

    assert_check_violation(
        &pool,
        "context bad type",
        &format!(
            "INSERT INTO network_facility_context (
                 facility_id, source_key, context_type, value, unit, provenance
             ) VALUES ({facility_id}, 'WRI_POWER_PLANTS', 'X', 1, 'km', 'DERIVED')"
        ),
        &["network_facility_context_context_type_check"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_watchlist_curation_and_enum_extensions_match_contract(pool: PgPool) {
    let user_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('network-history-user', 'hash', 'user')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert user");
    let watchdog_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code,
             event_types
         ) VALUES (
             $1, 'Network history check', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/1/token', '1465',
             ARRAY['NETWORK_CHANGE']
         )
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    sqlx::query(
        "INSERT INTO network_entity_snapshots (
             entity_type, entity_id, source_key, snapshot_date, safe_state
         ) VALUES (
             'ROUTE', 1, 'OSM', '2026-12-18', '{\"name\":\"Test Route\"}'::jsonb
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid snapshot");

    assert_check_violation(
        &pool,
        "snapshot safe_state not object",
        "INSERT INTO network_entity_snapshots (
             entity_type, entity_id, source_key, snapshot_date, safe_state
         ) VALUES ('ROUTE', 2, 'OSM', '2026-12-18', '[]'::jsonb)",
        &["network_entity_snapshots_safe_state_check"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_change_events (
             entity_type, entity_id, entity_key, source_key, change_kind,
             changed_fields, before, after, snapshot_date
         ) VALUES (
             'ROUTE', 1, 'route:1', 'OSM', 'UPDATED', ARRAY['name'],
             '{\"name\":\"Old\"}'::jsonb, '{\"name\":\"New\"}'::jsonb, '2026-12-18'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid change event");

    assert_check_violation(
        &pool,
        "change kind bogus",
        "INSERT INTO network_change_events (
             entity_type, entity_id, source_key, change_kind, snapshot_date
         ) VALUES ('ROUTE', 2, 'OSM', 'X', '2026-12-18')",
        &["network_change_events_change_kind_check"],
    )
    .await;

    sqlx::query(
        "INSERT INTO network_trend_points (
             entity_type, entity_key, metric, period_date, value, unit, source_key
         ) VALUES (
             'COUNTRY', 'PL', 'routes_active', '2026-12-18', 10, 'count', 'OSM'
         )",
    )
    .execute(&pool)
    .await
    .expect("insert valid trend point");

    assert_check_violation(
        &pool,
        "trend metric bogus",
        "INSERT INTO network_trend_points (
             entity_type, entity_key, metric, period_date, value, unit, source_key
         ) VALUES ('COUNTRY', 'PL', 'not_a_metric', '2026-12-18', 10, 'count', 'OSM')",
        &["network_trend_points_metric_check"],
    )
    .await;

    let watchlist_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_watchlist (
             user_id, watchdog_id, entity_type, entity_key, change_filter
         ) VALUES ($1, $2, 'ROUTE', 'route:1', 'ROUTE_CHANGED')
         RETURNING id",
    )
    .bind(user_id)
    .bind(watchdog_id)
    .fetch_one(&pool)
    .await
    .expect("insert valid watchlist row");
    assert!(watchlist_id > 0);

    assert_check_violation(
        &pool,
        "watchlist duplicate",
        &format!(
            "INSERT INTO network_watchlist (
                 user_id, watchdog_id, entity_type, entity_key, change_filter
             ) VALUES ('{user_id}', '{watchdog_id}', 'ROUTE', 'route:1', 'ROUTE_CHANGED')"
        ),
        &["network_watchlist_uq"],
    )
    .await;

    // alert_events accepts NETWORK while preserving all existing entity types.
    for entity_type in [
        "STATION",
        "CHANNEL",
        "REPEATER",
        "TEST",
        "BTS_SITE",
        "SATELLITE",
        "NETWORK",
    ] {
        let sql = format!(
            "INSERT INTO alert_events (
                 watchdog_id, user_id, event_type, entity_type, entity_id,
                 title, body, dedupe_key
             ) VALUES (
                 '{watchdog_id}', '{user_id}', 'NETWORK_CHANGE', '{entity_type}',
                 'route:1', 'Title', 'Body', md5('{entity_type}')
             )"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("alert_events entity_type {entity_type}: {error}"));
    }
    assert_check_violation(
        &pool,
        "alert entity bogus",
        &format!(
            "INSERT INTO alert_events (
                 watchdog_id, user_id, event_type, entity_type, entity_id,
                 title, body, dedupe_key
             ) VALUES (
                 '{watchdog_id}', '{user_id}', 'NETWORK_CHANGE', 'BOGUS',
                 'route:1', 'Title', 'Body', md5('bogus')
             )"
        ),
        &["alert_events_entity_chk"],
    )
    .await;

    // user_favorites preserves existing types and accepts the W7 NETWORK_* types.
    for entity_type in [
        "STATION",
        "BTS_SITE",
        "REPEATER",
        "NETWORK_CITY",
        "NETWORK_ROUTE",
        "NETWORK_IXP",
        "NETWORK_ASN",
        "NETWORK_LANDING",
        "NETWORK_FACILITY",
    ] {
        let sql = format!(
            "INSERT INTO user_favorites (user_id, entity_type, entity_key)
             VALUES ('{user_id}', '{entity_type}', 'key')"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("user_favorites type {entity_type}: {error}"));
    }
    assert_check_violation(
        &pool,
        "favorite bogus type",
        &format!(
            "INSERT INTO user_favorites (user_id, entity_type, entity_key)
             VALUES ('{user_id}', 'BOGUS', 'key')"
        ),
        &["user_favorites_type_chk"],
    )
    .await;

    let rule_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, reason, actor_user_id
         ) VALUES ('SUPPRESS', 'ROUTE', 1, 'Test suppression', $1)
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert valid curation rule");
    assert!(rule_id > 0);

    assert_check_violation(
        &pool,
        "SUPPRESS with target",
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason
         ) VALUES ('SUPPRESS', 'ROUTE', 1, 2, 'Bad target')",
        &["network_curation_target_chk"],
    )
    .await;
    assert_check_violation(
        &pool,
        "MERGE self",
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason
         ) VALUES ('MERGE', 'ROUTE', 1, 1, 'Self merge')",
        &["network_curation_target_chk"],
    )
    .await;
    assert_check_violation(
        &pool,
        "DISMISS without conflict",
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, reason
         ) VALUES ('DISMISS_CONFLICT', 'CONFLICT', 1, 'No key')",
        &["network_curation_target_chk"],
    )
    .await;

    let merge_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason
         ) VALUES ('MERGE', 'ROUTE', 2, 3, 'Duplicate merge')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert MERGE rule");
    let duplicate = sqlx::query(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason
         ) VALUES ('MERGE', 'ROUTE', 2, 3, 'Duplicate active merge')",
    )
    .execute(&pool)
    .await
    .expect_err("duplicate active curation rule must fail");
    assert_eq!(
        constraint_of(&duplicate),
        Some("network_curation_active_uq")
    );

    sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = $1")
        .bind(merge_id)
        .execute(&pool)
        .await
        .expect("deactivate rule");
    sqlx::query(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, reason
         ) VALUES ('MERGE', 'ROUTE', 2, 3, 'New active after deactivate')",
    )
    .execute(&pool)
    .await
    .expect("re-activate different rule after deactivating prior");

    sqlx::query(
        "INSERT INTO network_curation_rules (
             action, entity_type, conflict_key, reason
         ) VALUES ('DISMISS_CONFLICT', 'CONFLICT', 'sha256:abc', 'Dismiss conflict')",
    )
    .execute(&pool)
    .await
    .expect("insert DISMISS_CONFLICT rule");
}
