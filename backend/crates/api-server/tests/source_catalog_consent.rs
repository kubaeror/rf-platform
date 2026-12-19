//! Migration 0060 source catalog consent and network-infrastructure gate tests.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server source_catalog_consent -- --ignored`
//!
//! `NETWORK_INFRA` requires non-empty licence, attribution, terms URL, and
//! privacy review metadata. A source with `consent_required = true` may only
//! become licensed as `approved` once both a non-blank `consent_reference` and
//! a `consent_date` are recorded. PeeringDB is seeded as an approved, enabled
//! source on the AUP basis with `consent_required = false`.

use sqlx::PgPool;

fn constraint_of(error: &sqlx::Error) -> Option<&str> {
    error.as_database_error().and_then(|db| db.constraint())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_catalog_consent_requires_reference_and_date_before_approval(pool: PgPool) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url, privacy_review,
             enabled, auth_mode, key_free, license_status, data_freshness,
             consent_required
         ) VALUES (
             'TEST_CONSENT', 'Test consent source', 'NETWORK_INFRA',
             'Test licence', 'Test attribution', 'https://example.test/terms',
             'Test privacy review', false, 'FREE_NO_KEY', true, 'pending',
             'DAILY', true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert temporary TEST_CONSENT source");

    let without_consent = sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved'
         WHERE key = 'TEST_CONSENT'",
    )
    .execute(&pool)
    .await
    .expect_err("approving consent-required source without consent must fail");
    assert_eq!(
        constraint_of(&without_consent),
        Some("source_catalog_consent_chk"),
        "unexpected error: {without_consent}"
    );

    let blank_reference = sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved',
             consent_reference = '   ',
             consent_date = '2026-12-18'
         WHERE key = 'TEST_CONSENT'",
    )
    .execute(&pool)
    .await
    .expect_err("approving consent-required source with blank reference must fail");
    assert_eq!(
        constraint_of(&blank_reference),
        Some("source_catalog_consent_chk"),
        "unexpected error: {blank_reference}"
    );

    let missing_date = sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved',
             consent_reference = 'https://example.test/consent-1',
             consent_date = NULL
         WHERE key = 'TEST_CONSENT'",
    )
    .execute(&pool)
    .await
    .expect_err("approving consent-required source without consent date must fail");
    assert_eq!(
        constraint_of(&missing_date),
        Some("source_catalog_consent_chk"),
        "unexpected error: {missing_date}"
    );

    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved',
             consent_reference = 'https://example.test/consent-1',
             consent_date = '2026-12-18'
         WHERE key = 'TEST_CONSENT'",
    )
    .execute(&pool)
    .await
    .expect("approving consent-required source with reference and date must succeed");

    let (status, reference, date): (String, Option<String>, Option<chrono::NaiveDate>) =
        sqlx::query_as(
            "SELECT license_status, consent_reference, consent_date
             FROM source_catalog
             WHERE key = 'TEST_CONSENT'",
        )
        .fetch_one(&pool)
        .await
        .expect("read TEST_CONSENT");
    assert_eq!(status, "approved");
    assert_eq!(reference.as_deref(), Some("https://example.test/consent-1"));
    assert_eq!(
        date,
        Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap())
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_catalog_consent_network_infra_requires_metadata(pool: PgPool) {
    for (column, statement) in [
        (
            "terms_url",
            "UPDATE source_catalog SET terms_url = NULL WHERE key = 'PEERINGDB'",
        ),
        (
            "license",
            "UPDATE source_catalog SET license = '   ' WHERE key = 'PEERINGDB'",
        ),
        (
            "attribution",
            "UPDATE source_catalog SET attribution = '   ' WHERE key = 'PEERINGDB'",
        ),
        (
            "privacy_review",
            "UPDATE source_catalog SET privacy_review = '   ' WHERE key = 'PEERINGDB'",
        ),
    ] {
        let error = sqlx::query(statement)
            .execute(&pool)
            .await
            .expect_err("clearing NETWORK_INFRA metadata must fail");
        assert_eq!(
            constraint_of(&error),
            Some("source_catalog_network_meta_chk"),
            "unexpected error for {column}: {error}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_catalog_consent_peeringdb_seed_is_approved_on_aup_basis(pool: PgPool) {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        String,
        bool,
        String,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    ) = sqlx::query_as(
        "SELECT name, category, enabled, license_status, consent_required,
                terms_url, license, attribution, privacy_review
         FROM source_catalog
         WHERE key = 'PEERINGDB'",
    )
    .fetch_one(&pool)
    .await
    .expect("PEERINGDB seed");

    assert_eq!(row.0, "PeeringDB");
    assert_eq!(row.1, "NETWORK_INFRA");
    assert!(row.2, "PEERINGDB must be enabled");
    assert_eq!(row.3, "approved");
    assert!(!row.4, "PEERINGDB must not require written consent");
    assert_eq!(row.5.as_deref(), Some("https://www.peeringdb.com/aup"));
    assert_eq!(
        row.6.as_deref(),
        Some("PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)")
    );
    assert_eq!(row.7.as_deref(), Some("PeeringDB"));
    assert!(
        row.8.contains("non-commercial") || row.8.contains("niekomercyjny"),
        "privacy review must record the non-commercial AUP basis: {}",
        row.8
    );

    let (worker_category, data_category, endpoint, enabled): (String, String, String, bool) =
        sqlx::query_as(
            "SELECT category, data_category, endpoint, enabled
             FROM worker_catalog
             WHERE worker = 'c13-peeringdb'",
        )
        .fetch_one(&pool)
        .await
        .expect("c13-peeringdb worker seed");
    assert_eq!(worker_category, "NETWORK_INFRA");
    assert_eq!(data_category, "NETWORK_FACILITIES");
    assert_eq!(endpoint, "https://public.peeringdb.com/");
    assert!(enabled);
}
