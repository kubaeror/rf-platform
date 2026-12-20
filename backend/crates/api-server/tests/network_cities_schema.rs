//! Migration 0061 network cities, external refs, and boundary schema tests.
//!
//! Run with a local PostGIS database:
//! `cargo test -p api-server network_cities_schema -- --ignored`

use sqlx::PgPool;

fn constraint_of(error: &sqlx::Error) -> Option<&str> {
    error.as_database_error().and_then(|db| db.constraint())
}

async fn ensure_geonames_source(pool: &PgPool) {
    // Migration 0062 owns the production GEONAMES seed; at schema 61 the
    // table has no GEONAMES row yet, so the test inserts a transient minimal
    // NETWORK_INFRA source that remains valid after 0062 is applied.
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url, privacy_review,
             enabled, auth_mode, key_free, license_status, data_freshness
         ) VALUES (
             'GEONAMES', 'GeoNames cities', 'NETWORK_INFRA', 'CC BY 4.0',
             '© GeoNames (https://www.geonames.org/)', 'https://www.geonames.org/',
             'Brak danych osobowych; publiczne nazwy miejscowości, współrzędne, populacja i strefa czasowa; bez nazw użytkowników.',
             true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'
         )
         ON CONFLICT (key) DO NOTHING",
    )
    .execute(pool)
    .await
    .expect("insert transient GEONAMES source");
}

async fn insert_pl_city(pool: &PgPool, city_key: &str, external_id: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             population, population_year, timezone, source_key, external_id
         ) VALUES (
             'PL', $1, 'Warszawa', 'warszawa',
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
             1790651, 2021, 'Europe/Warsaw', 'GEONAMES', $2
         )
         RETURNING id",
    )
    .bind(city_key)
    .bind(external_id)
    .fetch_one(pool)
    .await
    .expect("insert PL city")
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

#[derive(sqlx::FromRow)]
struct CountryRow {
    code: String,
    iso3: String,
    name_pl: String,
    name_en: String,
    region: String,
    eu_member: bool,
    in_scope: bool,
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_city_sequences_have_backup_only_privileges(pool: PgPool) {
    ensure_sequence_privilege_matrix(
        &pool,
        &["network_cities_id_seq", "network_city_boundaries_id_seq"],
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geo_countries_seed_covers_europe_with_pl_de_gb(pool: PgPool) {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM geo_countries")
        .fetch_one(&pool)
        .await
        .expect("count seeded geo_countries");
    assert!(
        count >= 45,
        "Europe country seed must contain at least 45 rows, got {count}"
    );
    assert_eq!(count, 50, "closed Europe country seed must contain 50 rows");

    for (code, iso3, name_pl, name_en, region, eu_member) in [
        ("PL", "POL", "Polska", "Poland", "EU", true),
        ("DE", "DEU", "Niemcy", "Germany", "EU", true),
        (
            "GB",
            "GBR",
            "Wielka Brytania",
            "United Kingdom",
            "OTHER_EUROPE",
            false,
        ),
    ] {
        let row: CountryRow = sqlx::query_as(
            "SELECT code, iso3, name_pl, name_en, region, eu_member, in_scope
             FROM geo_countries
             WHERE code = $1",
        )
        .bind(code)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("missing seeded country {code}: {error}"));

        assert_eq!(row.code, code);
        assert_eq!(row.iso3, iso3);
        assert_eq!(row.name_pl, name_pl);
        assert_eq!(row.name_en, name_en);
        assert_eq!(row.region, region);
        assert_eq!(row.eu_member, eu_member);
        assert!(row.in_scope, "{code} must be in scope by default");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_insert_with_geonames_source_works_and_rejects_blank_city_key(pool: PgPool) {
    ensure_geonames_source(&pool).await;

    let city_id = insert_pl_city(&pool, "pl:warszawa-1", "1").await;
    let (city_key, source_key, active): (String, String, bool) =
        sqlx::query_as("SELECT city_key, source_key, active FROM network_cities WHERE id = $1")
            .bind(city_id)
            .fetch_one(&pool)
            .await
            .expect("read inserted city");
    assert_eq!(city_key, "pl:warszawa-1");
    assert_eq!(source_key, "GEONAMES");
    assert!(active);

    let error = sqlx::query(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             source_key, external_id
         ) VALUES (
             'PL', '   ', 'Kraków', 'krakow',
             ST_SetSRID(ST_MakePoint(19.9445, 50.0647), 4326)::geography,
             'GEONAMES', '2'
         )",
    )
    .execute(&pool)
    .await
    .expect_err("blank city_key must be rejected");
    assert_eq!(
        constraint_of(&error),
        Some("network_cities_city_key_chk"),
        "unexpected error: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn boundary_accepts_multipolygon_and_rejects_unknown_type(pool: PgPool) {
    ensure_geonames_source(&pool).await;
    let city_id = insert_pl_city(&pool, "pl:warszawa-1", "1").await;

    let boundary_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code,
             admin_code, population, area_km2, geom
         ) VALUES (
             $1, 'GEONAMES', 'boundary-1', 'ADMIN', 'Warszawa', 'PL',
             'PL-MZ', 3200000, 517.20,
             ST_GeomFromText(
                 'MULTIPOLYGON(((20.8 52.0, 21.3 52.0, 21.3 52.4, 20.8 52.4, 20.8 52.0)))',
                 4326
             )
         )
         RETURNING id",
    )
    .bind(city_id)
    .fetch_one(&pool)
    .await
    .expect("insert valid MultiPolygon boundary");

    let geometry_type: String = sqlx::query_scalar(
        "SELECT lower(GeometryType(geom)) FROM network_city_boundaries WHERE id = $1",
    )
    .bind(boundary_id)
    .fetch_one(&pool)
    .await
    .expect("read boundary geometry type");
    assert_eq!(geometry_type, "multipolygon");

    let error = sqlx::query(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code, geom
         ) VALUES (
             $1, 'GEONAMES', 'boundary-2', 'X', 'Warszawa', 'PL',
             ST_GeomFromText(
                 'MULTIPOLYGON(((20.8 52.0, 21.3 52.0, 21.3 52.4, 20.8 52.4, 20.8 52.0)))',
                 4326
             )
         )",
    )
    .bind(city_id)
    .execute(&pool)
    .await
    .expect_err("boundary_type outside the allowlist must be rejected");
    assert_eq!(
        constraint_of(&error),
        Some("network_city_boundaries_boundary_type_check"),
        "unexpected error: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn deleting_country_with_existing_city_is_rejected_by_fk(pool: PgPool) {
    ensure_geonames_source(&pool).await;
    let city_id = insert_pl_city(&pool, "pl:warszawa-1", "1").await;

    let error = sqlx::query("DELETE FROM geo_countries WHERE code = 'PL'")
        .execute(&pool)
        .await
        .expect_err("deleting a referenced country must fail");
    assert_eq!(
        constraint_of(&error),
        Some("network_cities_country_code_fkey"),
        "unexpected error: {error}"
    );

    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM network_cities WHERE id = $1")
        .bind(city_id)
        .fetch_one(&pool)
        .await
        .expect("city count");
    assert_eq!(remaining, 1);
}
