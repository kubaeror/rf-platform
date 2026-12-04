mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn phase_b_sources_workers_and_tables_are_seeded(pool: PgPool) {
    let sources: Vec<(String, bool, String, String)> = sqlx::query_as(
        "SELECT key, enabled, license_status, acquisition_mode
         FROM source_catalog
         WHERE key IN ('UKE_HOTSPOTS','UKE_TELECOM_OPERATORS',
                       'UKE_UNLICENSED_EQUIPMENT','UKE_SIIB_BROADBAND','UKE_NUMBERING')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(sources.len(), 5);
    assert!(
        sources
            .iter()
            .all(|s| s.1 && s.2 == "approved" && s.3 == "AUTO_BULK")
    );

    let workers: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT worker, data_category, fetch_mode FROM worker_catalog
         WHERE worker IN ('uke-hotspots-worker','uke-telecom-operators-worker',
                          'uke-unlicensed-equipment-worker','uke-siib-broadband-worker',
                          'uke-numbering-worker')
         ORDER BY worker",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(workers.len(), 5);
    assert_eq!(
        workers.iter().map(|w| w.1.as_str()).collect::<Vec<_>>(),
        vec![
            "EXTERNAL_SITES",
            "NUMBERING",
            "BROADBAND",
            "OPERATORS",
            "EQUIPMENT"
        ]
    );

    for table in [
        "external_equipment",
        "external_equipment_stations",
        "numbering_plans",
        "broadband_sites",
    ] {
        let exists: bool =
            sqlx::query_scalar("SELECT to_regclass(format('public.%I', $1)) IS NOT NULL")
                .bind(table)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(exists, "missing table {table}");
    }

    let freshness: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key IN ('UKE_HOTSPOTS','UKE_TELECOM_OPERATORS',
                              'UKE_UNLICENSED_EQUIPMENT','UKE_SIIB_BROADBAND',
                              'UKE_NUMBERING')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(freshness, 5);
}
