//! Shared helpers for written-consent source-gate regression tests.
//!
//! `source_catalog_consent_chk` normally prevents an approved source with
//! `consent_required = true` from lacking consent evidence. Tests that need to
//! exercise the query-level predicate drop that constraint inside their fresh
//! `#[sqlx::test]` database, then set explicit reference/date combinations.
//! Only isolated test databases are ever modified.

use sqlx::PgPool;

pub async fn drop_consent_constraint(pool: &PgPool) {
    sqlx::query("ALTER TABLE source_catalog DROP CONSTRAINT IF EXISTS source_catalog_consent_chk")
        .execute(pool)
        .await
        .expect("drop source_catalog_consent_chk in isolated test database");
}

pub async fn set_complete_consent(pool: &PgPool, key: &str) {
    set_consent_evidence(
        pool,
        key,
        true,
        Some("TEST-CONSENT-REF"),
        Some("2026-12-18"),
    )
    .await;
}

pub async fn set_complete_consent_keys(pool: &PgPool, keys: &[&str]) {
    for key in keys {
        set_complete_consent(pool, key).await;
    }
}

pub async fn set_consent_evidence(
    pool: &PgPool,
    key: &str,
    required: bool,
    reference: Option<&str>,
    date: Option<&str>,
) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true,
             license_status = 'approved',
             consent_required = $2,
             consent_reference = $3,
             consent_date = $4::date
         WHERE key = $1",
    )
    .bind(key)
    .bind(required)
    .bind(reference)
    .bind(date)
    .execute(pool)
    .await
    .expect("set source consent evidence");
}

pub async fn set_incomplete_consent_variant(pool: &PgPool, key: &str, variant: usize) {
    match variant {
        0 => set_consent_evidence(pool, key, true, None, Some("2026-12-18")).await,
        1 => set_consent_evidence(pool, key, true, Some("   "), Some("2026-12-18")).await,
        _ => set_consent_evidence(pool, key, true, Some("TEST-CONSENT-REF"), None).await,
    }
}
