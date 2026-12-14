//! Database tests for the derived BTS matcher.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test bts_matcher_db -- --ignored`

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;
use worker_runtime::RunStats;
use worker_runtime::load_policy;
use worker_runtime::sources::bts_matcher;

const METRES_PER_DEGREE_LAT: f64 = 111_195.0;

fn lat_offset(metres: f64) -> f64 {
    metres / METRES_PER_DEGREE_LAT
}

async fn run_matcher(pool: &PgPool) -> anyhow::Result<Option<RunStats>> {
    let policy = load_policy(pool, bts_matcher::SOURCE)
        .await
        .expect("the BTS_MATCH source policy");
    bts_matcher::run(pool, &policy).await
}

async fn seed_operator(pool: &PgPool, name: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ($1, lower($1))
         ON CONFLICT (name) DO UPDATE SET normalized_name = EXCLUDED.normalized_name
         RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("operator row")
}

struct UkeSeed {
    label: String,
    operator_id: Option<i32>,
    site_ref: Option<String>,
    network_type: String,
    status: String,
    lon: f64,
    lat: f64,
    valid_from: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
}

impl UkeSeed {
    fn new(label: &str, network_type: &str, lat: f64, lon: f64) -> Self {
        Self {
            label: label.to_string(),
            operator_id: None,
            site_ref: None,
            network_type: network_type.to_string(),
            status: "ACTIVE".to_string(),
            lon,
            lat,
            valid_from: None,
            last_seen_snapshot: None,
        }
    }

    fn operator(mut self, operator_id: i32, site_ref: &str) -> Self {
        self.operator_id = Some(operator_id);
        self.site_ref = Some(site_ref.to_string());
        self
    }

    fn status(mut self, status: &str) -> Self {
        self.status = status.to_string();
        self
    }
}

async fn insert_uke(pool: &PgPool, seed: &UkeSeed) -> Uuid {
    let business_key = format!("{label:0<64}", label = seed.label);
    let row_hash = format!("{label:0<64}", label = seed.label);
    sqlx::query_scalar(
        "INSERT INTO network_sites
             (business_key, source_type, permit_number, operator_id, network_type,
              band_min_hz, band_max_hz, site_ref, location, location_name, teryt_code,
              status, valid_from, last_seen_snapshot, source_dataset, source_url,
              source_license, retrieved_at, row_hash)
         VALUES ($1, 'UKE_RRL', $2, $3, $4, 1800000000, 1880000000, $5,
                 ST_SetSRID(ST_MakePoint($6, $7), 4326)::geography,
                 'Test site', '1465011', $8::station_status, $9, $10,
                 'RRL', 'https://example.test/rrl', 'CC BY 4.0', now(), $11)
         RETURNING id",
    )
    .bind(business_key)
    .bind(format!("PERMIT-{}", seed.label))
    .bind(seed.operator_id)
    .bind(&seed.network_type)
    .bind(&seed.site_ref)
    .bind(seed.lon)
    .bind(seed.lat)
    .bind(&seed.status)
    .bind(seed.valid_from)
    .bind(seed.last_seen_snapshot)
    .bind(row_hash)
    .fetch_one(pool)
    .await
    .expect("network site row")
}

struct CellSeed {
    external_id: String,
    radio: String,
    mnc: Option<i16>,
    /// `(longitude, latitude)`.
    location: Option<(f64, f64)>,
    range_m: Option<i32>,
    samples: Option<i32>,
}

impl CellSeed {
    fn new(external_id: &str, radio: &str, mnc: Option<i16>, location: Option<(f64, f64)>) -> Self {
        Self {
            external_id: external_id.to_string(),
            radio: radio.to_string(),
            mnc,
            location,
            range_m: None,
            samples: None,
        }
    }

    fn range(mut self, range_m: i32) -> Self {
        self.range_m = Some(range_m);
        self
    }

    fn samples(mut self, samples: i32) -> Self {
        self.samples = Some(samples);
        self
    }
}

async fn insert_cell(pool: &PgPool, seed: &CellSeed) -> i64 {
    let query = match seed.location {
        Some((lon, lat)) => sqlx::query_scalar(
            "INSERT INTO cell_sites
                 (source_key, external_id, radio, mcc, mnc, lac, cid, location,
                  range_m, samples, first_seen_at, updated_at, fetched_at, active,
                  license, attribution)
             VALUES ('OPENCELLID', $1, $2, 260, $3, 1, 1,
                     ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
                     $6, $7, now() - interval '1 day', now() - interval '1 hour',
                     now(), true, 'CC BY-SA 4.0', $8)
             RETURNING id",
        )
        .bind(&seed.external_id)
        .bind(&seed.radio)
        .bind(seed.mnc)
        .bind(lon)
        .bind(lat)
        .bind(seed.range_m)
        .bind(seed.samples)
        .bind(bts_matcher::ATTRIBUTION),
        None => sqlx::query_scalar(
            "INSERT INTO cell_sites
                 (source_key, external_id, radio, mcc, mnc, lac, cid, location,
                  range_m, samples, first_seen_at, updated_at, fetched_at, active,
                  license, attribution)
             VALUES ('OPENCELLID', $1, $2, 260, $3, 1, 1, NULL,
                     $4, $5, now() - interval '1 day', now() - interval '1 hour',
                     now(), true, 'CC BY-SA 4.0', $6)
             RETURNING id",
        )
        .bind(&seed.external_id)
        .bind(&seed.radio)
        .bind(seed.mnc)
        .bind(seed.range_m)
        .bind(seed.samples)
        .bind(bts_matcher::ATTRIBUTION),
    };
    query.fetch_one(pool).await.expect("cell site row")
}

async fn insert_operator_alias(
    pool: &PgPool,
    mcc: i16,
    mnc: i16,
    operator_key: &str,
    is_active: bool,
) {
    sqlx::query(
        "INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key, is_active)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (mcc, mnc) DO UPDATE SET
             operator_key = EXCLUDED.operator_key,
             is_active = EXCLUDED.is_active,
             updated_at = now()",
    )
    .bind(mcc)
    .bind(mnc)
    .bind(operator_key)
    .bind(is_active)
    .execute(pool)
    .await
    .expect("operator MNC alias row");
}

async fn site_rows(pool: &PgPool) -> Vec<(String, String, String, i16, Option<String>)> {
    sqlx::query_as(
        "SELECT site_key, operator_key, match_state, confidence, match_method
         FROM bts_sites ORDER BY site_key",
    )
    .fetch_all(pool)
    .await
    .expect("derived site rows")
}

async fn member_count(pool: &PgPool, site_key: &str, source_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM bts_site_members WHERE site_key = $1 AND source_key = $2",
    )
    .bind(site_key)
    .bind(source_key)
    .fetch_one(pool)
    .await
    .expect("member count")
}

async fn total_member_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM bts_site_members")
        .fetch_one(pool)
        .await
        .expect("total member count")
}

async fn table_fingerprint(pool: &PgPool, table: &str) -> (i64, Option<String>) {
    let sql = match table {
        "network_sites" => {
            "SELECT count(*), md5(string_agg(row_value::text, ',' ORDER BY row_value::text))
             FROM (SELECT t AS row_value FROM network_sites t) rows"
        }
        "cell_sites" => {
            "SELECT count(*), md5(string_agg(row_value::text, ',' ORDER BY row_value::text))
             FROM (SELECT t AS row_value FROM cell_sites t) rows"
        }
        other => panic!("unsupported fingerprint table {other}"),
    };
    sqlx::query_as(sql)
        .fetch_one(pool)
        .await
        .expect("table fingerprint")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn two_uke_bands_at_one_site_become_one_bts(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    let mut lte = UkeSeed::new("WAW-01-LTE", "LTE", 52.2, 21.0).operator(orange, "WAW-01");
    lte.valid_from = NaiveDate::from_ymd_opt(2020, 1, 1);
    lte.last_seen_snapshot = NaiveDate::from_ymd_opt(2026, 1, 1);
    insert_uke(&pool, &lte).await;
    let mut nr = UkeSeed::new("WAW-01-NR", "NR", 52.2, 21.0).operator(orange, "WAW-01");
    nr.valid_from = NaiveDate::from_ymd_opt(2022, 1, 1);
    nr.last_seen_snapshot = NaiveDate::from_ymd_opt(2026, 6, 1);
    insert_uke(&pool, &nr).await;

    let stats = run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    assert_eq!(stats.seen, 1, "one UKE group and no cells");
    assert_eq!(stats.changed, 3, "one site plus two UKE members");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].1, "orange");
    assert_eq!(sites[0].2, "UKE_ONLY");
    assert_eq!(member_count(&pool, &sites[0].0, "UKE").await, 2);
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 0);

    let seen: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT first_seen_at, last_seen_at FROM bts_sites WHERE site_key = $1")
            .bind(&sites[0].0)
            .fetch_one(&pool)
            .await
            .expect("site seen window");
    let first = NaiveDate::from_ymd_opt(2020, 1, 1)
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|naive| naive.and_utc());
    let last = NaiveDate::from_ymd_opt(2026, 6, 1)
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|naive| naive.and_utc());
    assert_eq!(seen.0, first, "first_seen_at is the earliest valid_from");
    assert_eq!(
        seen.1, last,
        "last_seen_at is the latest last_seen_snapshot"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_only_site_has_no_opencellid_member_or_licence(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(orange, "WAW-01"),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let site: (String, String, i16, String, bool) = sqlx::query_as(
        "SELECT site_key, match_state, confidence, location_precision,
                location IS NOT NULL
         FROM bts_sites",
    )
    .fetch_one(&pool)
    .await
    .expect("UKE-only site");
    assert_eq!(site.1, "UKE_ONLY");
    assert_eq!(site.2, 100);
    assert_eq!(site.3, "UKE_PERMIT");
    assert!(site.4, "a canonical UKE site keeps its permit point");
    assert_eq!(member_count(&pool, &site.0, "UKE").await, 1);
    assert_eq!(member_count(&pool, &site.0, "OPENCELLID").await, 0);

    let licence_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'bts_sites'
           AND column_name IN ('license', 'licence', 'attribution')",
    )
    .fetch_one(&pool)
    .await
    .expect("licence column check");
    assert_eq!(
        licence_columns, 0,
        "licences are derived from the members, never stored on bts_sites"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn close_same_operator_cell_matches(pool: PgPool) {
    let play = seed_operator(&pool, "P4 sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("KRA-01", "LTE", 52.2, 21.0).operator(play, "KRA-01"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:6:1:1",
            "LTE",
            Some(6),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1, "the matched cell gets no standalone site");
    assert_eq!(sites[0].2, "MATCHED");
    assert_eq!(sites[0].3, 99, "distance, samples, and radio cap at 99");
    assert_eq!(sites[0].4.as_deref(), Some("operator_tech_distance"));
    assert_eq!(member_count(&pool, &sites[0].0, "UKE").await, 1);
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 1);

    let cell_member: (String, i16) =
        sqlx::query_as("SELECT site_key, confidence FROM bts_site_members WHERE cell_site_id = $1")
            .bind(cell_id)
            .fetch_one(&pool)
            .await
            .expect("cell member");
    assert_eq!(cell_member.0, sites[0].0);
    assert_eq!(cell_member.1, 99);

    let standalone: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_sites WHERE site_key LIKE 'cell:%'")
            .fetch_one(&pool)
            .await
            .expect("cell site count");
    assert_eq!(standalone, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn distant_cell_stays_opencellid_only(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("POZ-01", "LTE", 52.2, 21.0).operator(plus, "POZ-01"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:600",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(600.0))),
        )
        .range(100),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "one UKE site and one cell-only site");
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    let cell = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("cell-only site");
    assert_eq!(uke.2, "UKE_ONLY");
    assert_eq!(cell.2, "OPENCELLID_ONLY");
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
    assert_eq!(member_count(&pool, &cell.0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_inside_candidate_radius_but_beyond_cell_range_stays_opencellid_only(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("POZ-01", "LTE", 52.2, 21.0).operator(plus, "POZ-01"),
    )
    .await;
    // 300 m is inside the 500 m candidate radius, so this pair reaches the
    // per-cell `distance_m > radius` branch that the 600 m case never hits.
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:300",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(300.0))),
        )
        .range(100),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "one UKE site and one cell-only site");
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    let cell = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("cell-only site");
    assert_eq!(uke.2, "UKE_ONLY");
    assert_eq!(cell.2, "OPENCELLID_ONLY");
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
    assert_eq!(member_count(&pool, &cell.0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_at_three_hundred_metres_matches_when_the_range_allows_it(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("POZ-01", "LTE", 52.2, 21.0).operator(plus, "POZ-01"),
    )
    .await;
    // Positive contrast for the radius branch: the same 300 m distance with a
    // 500 m range (clamped to 500) must match, so the rejection above comes
    // from the cell's range, not from the candidate radius or technology.
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:300ok",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(300.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1, "the cell matches the only UKE candidate");
    assert_eq!(sites[0].2, "MATCHED");
    assert_eq!(
        sites[0].3, 90,
        "300 m of a 500 m range with samples and an exact radio match"
    );
    assert_eq!(member_count(&pool, &sites[0].0, "UKE").await, 1);
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn two_uke_candidates_mark_cell_ambiguous(pool: PgPool) {
    let play = seed_operator(&pool, "P4 sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("AMB-A", "LTE", 52.2, 21.0).operator(play, "AMB-A"),
    )
    .await;
    insert_uke(
        &pool,
        &UkeSeed::new("AMB-B", "LTE", 52.2 + lat_offset(50.0), 21.0).operator(play, "AMB-B"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:6:1:25",
            "LTE",
            Some(6),
            Some((21.0, 52.2 + lat_offset(25.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 3, "two UKE sites and one ambiguous cell site");
    let ambiguous = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("ambiguous cell site");
    assert_eq!(ambiguous.2, "AMBIGUOUS");
    assert_eq!(ambiguous.3, 0);
    assert_eq!(ambiguous.4.as_deref(), Some("multiple_candidates"));

    let cell_member_site: String =
        sqlx::query_scalar("SELECT site_key FROM bts_site_members WHERE cell_site_id = $1")
            .bind(cell_id)
            .fetch_one(&pool)
            .await
            .expect("the ambiguous cell keeps its own member");
    assert_eq!(cell_member_site, ambiguous.0);

    for site in sites.iter().filter(|site| site.0.starts_with("uke:")) {
        assert_eq!(site.2, "UKE_ONLY");
        assert_eq!(
            member_count(&pool, &site.0, "OPENCELLID").await,
            0,
            "an ambiguous cell is never silently attached to a candidate"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn different_operator_does_not_match(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(orange, "WAW-01"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:6:1:1", "LTE", Some(6), Some((21.0, 52.2))),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    assert_eq!(uke.2, "UKE_ONLY");
    assert_eq!(
        sites
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("cell-only site")
            .2,
        "OPENCELLID_ONLY"
    );
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cross_generation_same_operator_matches(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;

    let cell_location = (21.0, 52.2 + lat_offset(100.0));
    insert_cell(
        &pool,
        &CellSeed::new("GSM:260:1:1:cross", "GSM", Some(1), Some(cell_location)),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    let cross_site = site_rows(&pool).await;
    assert_eq!(cross_site.len(), 1);
    assert_eq!(cross_site[0].2, "MATCHED");
    let cross_confidence = cross_site[0].3;

    let cross_cell_id: i64 =
        sqlx::query_scalar("SELECT id FROM cell_sites WHERE external_id = 'GSM:260:1:1:cross'")
            .fetch_one(&pool)
            .await
            .expect("cross-generation cell");
    sqlx::query("DELETE FROM cell_sites WHERE id = $1")
        .bind(cross_cell_id)
        .execute(&pool)
        .await
        .expect("replace the cell with an exact-radio observation");
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:exact", "LTE", Some(1), Some(cell_location)),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    let exact_site = site_rows(&pool).await;
    assert_eq!(exact_site.len(), 1);
    assert_eq!(exact_site[0].2, "MATCHED");
    let exact_confidence = exact_site[0].3;

    assert!(
        cross_confidence >= 60,
        "the cross-generation match clears the threshold: {cross_confidence}"
    );
    assert!(
        exact_confidence > cross_confidence,
        "an exact radio match scores higher ({exact_confidence}) than a cross-generation match ({cross_confidence})"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gsm_r_never_matches_gsm(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("PKP-01", "GSM-R", 52.2, 21.0).operator(plus, "PKP-01"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("GSM:260:1:1:1", "GSM", Some(1), Some((21.0, 52.2))),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    assert_eq!(uke.2, "UKE_ONLY");
    assert_eq!(
        sites
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("cell-only site")
            .2,
        "OPENCELLID_ONLY"
    );
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn confirmed_dead_uke_never_matches_a_cell(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("DEAD-01", "LTE", 52.2, 21.0)
            .operator(plus, "DEAD-01")
            .status("CONFIRMED_DEAD"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:1", "LTE", Some(1), Some((21.0, 52.2))),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    assert_eq!(uke.2, "UKE_ONLY");
    assert_eq!(
        sites
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("cell-only site")
            .2,
        "OPENCELLID_ONLY"
    );
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_without_location_is_detail_only(pool: PgPool) {
    let cell_id = insert_cell(&pool, &CellSeed::new("LTE:260:3:1:1", "LTE", Some(3), None)).await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let site: (String, String, String, i16, bool) = sqlx::query_as(
        "SELECT site_key, match_state, location_precision, confidence,
                location IS NULL
         FROM bts_sites",
    )
    .fetch_one(&pool)
    .await
    .expect("detail-only site");
    assert_eq!(site.0, bts_matcher::cell_site_key(cell_id));
    assert_eq!(site.1, "OPENCELLID_ONLY");
    assert_eq!(site.2, "UNKNOWN");
    assert_eq!(site.3, 0);
    assert!(site.4, "a cell without a location is never mapped");
    assert_eq!(member_count(&pool, &site.0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn nearby_unmatched_cells_cluster_into_one_opencellid_site(pool: PgPool) {
    let ids = [
        insert_cell(
            &pool,
            &CellSeed::new("LTE:260:1:1:1", "LTE", Some(1), Some((21.0, 52.2))),
        )
        .await,
        insert_cell(
            &pool,
            &CellSeed::new(
                "LTE:260:1:1:2",
                "LTE",
                Some(1),
                Some((21.0, 52.2 + lat_offset(40.0))),
            ),
        )
        .await,
        insert_cell(
            &pool,
            &CellSeed::new(
                "LTE:260:1:1:3",
                "LTE",
                Some(1),
                Some((21.0, 52.2 + lat_offset(80.0))),
            ),
        )
        .await,
    ];

    let stats = run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    assert_eq!(stats.seen, 3);
    assert_eq!(stats.changed, 4, "one site plus three members");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1);
    let anchor = *ids.iter().min().expect("cell ids");
    assert_eq!(sites[0].0, bts_matcher::cell_site_key(anchor));
    assert_eq!(sites[0].2, "OPENCELLID_ONLY");
    assert_eq!(sites[0].3, 0);
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 3);

    let precision: String =
        sqlx::query_scalar("SELECT location_precision FROM bts_sites WHERE site_key = $1")
            .bind(&sites[0].0)
            .fetch_one(&pool)
            .await
            .expect("cluster precision");
    assert_eq!(precision, "ESTIMATED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn same_mnc_cells_120m_apart_cluster_together(pool: PgPool) {
    // MNC 9 is not a Polish operator MNC, so the cells never match a UKE
    // permit and stay clusterable. 120 m is inside the intended 150 m
    // DBSCAN radius, so both cells must share one OpenCelliD-only site.
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:120a", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:120b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(120.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(
        sites.len(),
        1,
        "cells 120 m apart fall inside the 150 m DBSCAN radius"
    );
    assert_eq!(sites[0].2, "OPENCELLID_ONLY");
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn same_mnc_cells_180m_apart_stay_in_separate_clusters(pool: PgPool) {
    // This pair pins the outer boundary of the new 150 m radius: 180 m must
    // stay two sites under the metric EPSG:32634 clustering. The old 3857
    // clustering also separated it (~294 pseudo-units at Poland's latitude,
    // above the 150-unit eps), so this test guards the radius itself, not
    // the old-vs-new behaviour; the 120 m case above is the discriminator
    // (120 m ≈ 194 pseudo-units, which the old code wrongly separated).
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:180a", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:180b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(180.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(
        sites.len(),
        2,
        "cells 180 m apart exceed the 150 m DBSCAN radius"
    );
    for site in &sites {
        assert_eq!(site.2, "OPENCELLID_ONLY");
        assert_eq!(member_count(&pool, &site.0, "OPENCELLID").await, 1);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn different_mnc_cells_do_not_cluster(pool: PgPool) {
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:1", "LTE", Some(1), Some((21.0, 52.2))),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:2:1:2",
            "LTE",
            Some(2),
            Some((21.0, 52.2 + lat_offset(40.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "different MNCs never share a cluster site");
    for site in &sites {
        assert_eq!(site.2, "OPENCELLID_ONLY");
        assert_eq!(member_count(&pool, &site.0, "OPENCELLID").await, 1);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn null_mnc_cell_becomes_opencellid_only(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:null:1:1", "LTE", None, Some((21.0, 52.2))),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    assert_eq!(uke.2, "UKE_ONLY");
    let cell = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("cell-only site");
    assert_eq!(cell.1, "unknown");
    assert_eq!(cell.2, "OPENCELLID_ONLY");
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rebuild_is_idempotent_and_keeps_site_keys(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:matched",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        ),
    )
    .await;
    for (index, metres) in [300.0, 340.0].into_iter().enumerate() {
        insert_cell(
            &pool,
            &CellSeed::new(
                &format!("LTE:260:2:1:{index}"),
                "LTE",
                Some(2),
                Some((21.0, 52.2 + lat_offset(metres))),
            ),
        )
        .await;
    }

    run_matcher(&pool).await.expect("first run").expect("a run");
    let first_keys: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("first site keys");
    let first_members = total_member_count(&pool).await;

    run_matcher(&pool)
        .await
        .expect("second run")
        .expect("a run");
    let second_keys: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("second site keys");
    let second_members = total_member_count(&pool).await;

    assert_eq!(first_keys, second_keys);
    assert_eq!(first_members, second_members);
    assert_eq!(
        first_keys.len(),
        2,
        "the matched UKE site plus one OpenCelliD-only cluster"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_opencellid_rebuilds_uke_only(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:1", "LTE", Some(1), Some((21.0, 52.2))),
    )
    .await;
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OPENCELLID'")
        .execute(&pool)
        .await
        .expect("disable OPENCELLID");

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1, "only the UKE site remains");
    assert!(sites[0].0.starts_with("uke:"));
    assert_eq!(sites[0].2, "UKE_ONLY");
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 0);

    let cell_members: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_site_members WHERE source_key = 'OPENCELLID'")
            .fetch_one(&pool)
            .await
            .expect("cell member count");
    assert_eq!(cell_members, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn matcher_does_not_write_source_tables(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:1",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        ),
    )
    .await;

    let before_network = table_fingerprint(&pool, "network_sites").await;
    let before_cells = table_fingerprint(&pool, "cell_sites").await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    assert_eq!(
        table_fingerprint(&pool, "network_sites").await,
        before_network,
        "the matcher never writes network_sites"
    );
    assert_eq!(
        table_fingerprint(&pool, "cell_sites").await,
        before_cells,
        "the matcher never writes cell_sites"
    );
}

#[derive(sqlx::FromRow)]
struct FreshnessRow {
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    stale: bool,
    data_freshness: String,
    stale_after_secs: Option<i64>,
    last_error: Option<String>,
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn matcher_runs_under_the_least_privilege_role(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:1",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        ),
    )
    .await;
    // Two unmatched cells (MNC 9 is not a Polish operator MNC) 120 m apart
    // force the ST_Transform/ST_ClusterDBSCAN clustering path under the least
    // privilege role: the role must read public.spatial_ref_sys to resolve
    // SRIDs, or this run fails with insufficient privilege.
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:role-a",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(1000.0))),
        ),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:role-b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(1120.0))),
        ),
    )
    .await;

    let options = pool.connect_options().clone();
    let role_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|connection, _metadata| {
            Box::pin(async move {
                sqlx::query("SET ROLE rf_bts_matcher")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with((*options).clone())
        .await
        .expect("a pool running as rf_bts_matcher");

    let policy = load_policy(&pool, bts_matcher::SOURCE)
        .await
        .expect("BTS_MATCH policy");
    let stats = bts_matcher::run(&role_pool, &policy)
        .await
        .expect("the matcher role can rebuild the derived layer")
        .expect("a run");
    assert_eq!(
        stats.changed, 6,
        "the matched site plus three members, and one two-cell cluster plus two members"
    );

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "one matched site and one cell cluster");
    let matched = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("the matched UKE site");
    let cluster = sites
        .iter()
        .find(|site| site.0.starts_with("cell:"))
        .expect("the clustered cell site");
    assert_eq!(matched.2, "MATCHED");
    assert_eq!(
        matched.3, 93,
        "50 m at the default 150 m radius with an exact radio match"
    );
    assert_eq!(
        cluster.2, "OPENCELLID_ONLY",
        "the unmatched cells cluster under the role's spatial_ref_sys grant"
    );
    assert_eq!(member_count(&pool, &cluster.0, "OPENCELLID").await, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn matcher_records_source_freshness_success(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let freshness: FreshnessRow = sqlx::query_as(
        "SELECT last_success_at, last_attempt_at, stale, data_freshness,
                stale_after_secs, last_error
         FROM source_freshness WHERE source_key = 'BTS_MATCH'",
    )
    .fetch_one(&pool)
    .await
    .expect("BTS_MATCH freshness");
    assert!(
        freshness.last_success_at.is_some(),
        "last_success_at is written"
    );
    assert!(
        freshness.last_attempt_at.is_some(),
        "last_attempt_at is written"
    );
    assert!(!freshness.stale);
    assert_eq!(freshness.data_freshness, "HOURLY");
    assert_eq!(freshness.stale_after_secs, Some(7200));
    assert!(freshness.last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn samples_bonus_raises_match_confidence_by_ten(pool: PgPool) {
    // Cross-generation pairs (GSM cell vs LTE permit) at 200 m of a 500 m
    // range score 80 without the samples bonus; the same pair with
    // samples >= 20 scores 90. The two UKE sites sit far apart so each cell
    // has exactly one candidate.
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("SMP-A", "LTE", 52.2, 21.0).operator(orange, "SMP-A"),
    )
    .await;
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("SMP-B", "LTE", 52.6, 21.5).operator(plus, "SMP-B"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "GSM:260:3:1:few",
            "GSM",
            Some(3),
            Some((21.0, 52.2 + lat_offset(200.0))),
        )
        .range(500)
        .samples(5),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "GSM:260:1:1:many",
            "GSM",
            Some(1),
            Some((21.5, 52.6 + lat_offset(200.0))),
        )
        .range(500)
        .samples(30),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "both cells match their only candidate");
    let few = sites
        .iter()
        .find(|site| site.1 == "orange")
        .expect("the low-samples site");
    let many = sites
        .iter()
        .find(|site| site.1 == "plus")
        .expect("the high-samples site");
    assert_eq!(few.2, "MATCHED");
    assert_eq!(many.2, "MATCHED");
    assert_eq!(
        few.3, 80,
        "200 m of a 500 m range cross-generation without the samples bonus"
    );
    assert_eq!(
        many.3, 90,
        "samples >= 20 adds exactly 10 points below the 99 cap"
    );
    assert_eq!(many.3 - few.3, 10, "the samples bonus is 10 points");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_bts_match_leaves_derived_rows_untouched(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    let before: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("site keys");
    assert_eq!(before.len(), 1);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'BTS_MATCH'")
        .execute(&pool)
        .await
        .expect("disable BTS_MATCH");
    let policy = load_policy(&pool, bts_matcher::SOURCE)
        .await
        .expect("BTS_MATCH policy");
    assert!(!policy.enabled);

    let outcome = bts_matcher::run(&pool, &policy)
        .await
        .expect("a disabled matcher is a clean skip");
    assert!(outcome.is_none(), "a disabled source returns Ok(None)");

    let after: Vec<String> = sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
        .fetch_all(&pool)
        .await
        .expect("site keys");
    assert_eq!(
        before, after,
        "a disabled matcher leaves the old rows alone"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unapproved_bts_match_leaves_derived_rows_untouched(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    let before: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("site keys");
    assert_eq!(before.len(), 1);

    sqlx::query("UPDATE source_catalog SET license_status = 'pending' WHERE key = 'BTS_MATCH'")
        .execute(&pool)
        .await
        .expect("unapprove BTS_MATCH");
    let policy = load_policy(&pool, bts_matcher::SOURCE)
        .await
        .expect("BTS_MATCH policy");
    assert_eq!(policy.license_status, "pending");

    let outcome = bts_matcher::run(&pool, &policy)
        .await
        .expect("an unapproved matcher is a clean skip");
    assert!(outcome.is_none(), "an unapproved source returns Ok(None)");

    let after: Vec<String> = sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
        .fetch_all(&pool)
        .await
        .expect("site keys");
    assert_eq!(
        before, after,
        "an unapproved matcher leaves the old rows alone"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unapproved_opencellid_rebuilds_uke_only(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("WAW-01", "LTE", 52.2, 21.0).operator(plus, "WAW-01"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:1", "LTE", Some(1), Some((21.0, 52.2))),
    )
    .await;
    sqlx::query("UPDATE source_catalog SET license_status = 'pending' WHERE key = 'OPENCELLID'")
        .execute(&pool)
        .await
        .expect("unapprove OPENCELLID");

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1, "only the UKE site remains");
    assert!(sites[0].0.starts_with("uke:"));
    assert_eq!(sites[0].2, "UKE_ONLY");
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 0);

    let cell_members: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bts_site_members WHERE source_key = 'OPENCELLID'")
            .fetch_one(&pool)
            .await
            .expect("cell member count");
    assert_eq!(cell_members, 0);
}

async fn set_cell_sequence(pool: &PgPool, value: i64) {
    sqlx::query("SELECT setval(pg_get_serial_sequence('cell_sites', 'id'), $1)")
        .bind(value)
        .execute(pool)
        .await
        .expect("cell_sites id sequence");
}

async fn alias_rows(pool: &PgPool) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT alias_key, site_key, reason
         FROM bts_site_aliases ORDER BY alias_key",
    )
    .fetch_all(pool)
    .await
    .expect("alias rows")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cluster_membership_change_creates_one_stable_alias(pool: PgPool) {
    // A gap around the first ids lets a later-inserted cell become the new,
    // lower-id cluster anchor without reusing an id.
    set_cell_sequence(&pool, 1_000).await;
    let first = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:alias-a", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    let second = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:alias-b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(40.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("first matcher run")
        .expect("a run");

    let old_key = bts_matcher::cell_site_key(first.min(second));
    assert_eq!(
        site_rows(&pool)
            .await
            .iter()
            .filter(|site| site.0 == old_key)
            .count(),
        1,
        "the two nearby cells start in one cell site"
    );
    assert_eq!(member_count(&pool, &old_key, "OPENCELLID").await, 2);
    assert!(alias_rows(&pool).await.is_empty());

    // A new cell joins the cluster with a lower id, so it becomes the anchor
    // and the previous `cell:{anchor}` key disappears even though both old
    // member cells remain.
    set_cell_sequence(&pool, 500).await;
    let new_anchor = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:alias-c",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(20.0))),
        ),
    )
    .await;
    let new_key = bts_matcher::cell_site_key(new_anchor);
    assert_ne!(new_key, old_key);

    run_matcher(&pool)
        .await
        .expect("second matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert!(
        sites.iter().any(|site| site.0 == new_key),
        "the rebuilt cluster is anchored by the new cell"
    );
    assert!(
        !sites.iter().any(|site| site.0 == old_key),
        "the old anchor key disappears"
    );
    assert_eq!(member_count(&pool, &new_key, "OPENCELLID").await, 3);
    assert_eq!(
        alias_rows(&pool).await,
        vec![(
            old_key.clone(),
            new_key.clone(),
            "cluster_membership_changed".to_string(),
        )],
        "the old cluster key aliases the new cluster because every old member moved together"
    );

    run_matcher(&pool)
        .await
        .expect("third matcher run")
        .expect("a run");
    assert_eq!(
        alias_rows(&pool).await,
        vec![(old_key, new_key, "cluster_membership_changed".to_string(),)],
        "a rerun is idempotent: exactly one alias with a stable target"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn split_cluster_does_not_create_an_alias(pool: PgPool) {
    set_cell_sequence(&pool, 2_000).await;
    let anchor = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:split-a", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    let second = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:split-b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(40.0))),
        ),
    )
    .await;
    let third = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:split-c",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(80.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("first matcher run")
        .expect("a run");
    let old_key = bts_matcher::cell_site_key(anchor.min(second).min(third));
    assert_eq!(member_count(&pool, &old_key, "OPENCELLID").await, 3);

    // Remove the old anchor and split the remaining cells far apart, so the
    // old cluster's members no longer belong to one new `cell:` site.
    sqlx::query("DELETE FROM cell_sites WHERE id = $1")
        .bind(anchor)
        .execute(&pool)
        .await
        .expect("delete the old anchor cell");
    sqlx::query(
        "UPDATE cell_sites
         SET location = ST_SetSRID(ST_MakePoint(21.0, 52.4), 4326)::geography
         WHERE id = $1",
    )
    .bind(third)
    .execute(&pool)
    .await
    .expect("move the third cell away");

    run_matcher(&pool)
        .await
        .expect("second matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert!(
        !sites.iter().any(|site| site.0 == old_key),
        "the old cluster key is gone"
    );
    assert!(
        sites
            .iter()
            .any(|site| site.0 == bts_matcher::cell_site_key(second)),
        "the middle cell is its own site"
    );
    assert!(
        sites
            .iter()
            .any(|site| site.0 == bts_matcher::cell_site_key(third)),
        "the moved cell is its own site"
    );
    assert!(
        alias_rows(&pool).await.is_empty(),
        "a split cluster must not create an alias"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_site_changes_never_create_aliases(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    let network_site_id = insert_uke(
        &pool,
        &UkeSeed::new("WAW-ALIAS", "LTE", 52.2, 21.0).operator(plus, "WAW-ALIAS"),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("first matcher run")
        .expect("a run");
    assert_eq!(site_rows(&pool).await.len(), 1);

    sqlx::query("DELETE FROM network_sites WHERE id = $1")
        .bind(network_site_id)
        .execute(&pool)
        .await
        .expect("remove the UKE permit");

    run_matcher(&pool)
        .await
        .expect("second matcher run")
        .expect("a run");
    assert!(site_rows(&pool).await.is_empty());
    assert!(
        alias_rows(&pool).await.is_empty(),
        "UKE keys are stable by design; a disappearing UKE site is not aliased"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alias_retargets_when_the_same_old_key_disappears_again(pool: PgPool) {
    set_cell_sequence(&pool, 1_000).await;
    let first = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:retarget-a", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    let second = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:retarget-b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(40.0))),
        ),
    )
    .await;

    run_matcher(&pool).await.expect("run 1").expect("a run");
    let old_key = bts_matcher::cell_site_key(first.min(second));

    set_cell_sequence(&pool, 500).await;
    let first_target = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:retarget-c",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(20.0))),
        ),
    )
    .await;
    let first_target_key = bts_matcher::cell_site_key(first_target);

    run_matcher(&pool).await.expect("run 2").expect("a run");
    assert_eq!(
        alias_rows(&pool).await,
        vec![(
            old_key.clone(),
            first_target_key.clone(),
            "cluster_membership_changed".to_string(),
        )]
    );

    // Make the old anchor a lone cell site again so the same alias key becomes
    // a previous `cell:` site in the following rebuild.
    sqlx::query(
        "UPDATE cell_sites
         SET location = ST_SetSRID(ST_MakePoint(21.0, 52.6), 4326)::geography
         WHERE id = $1",
    )
    .bind(first)
    .execute(&pool)
    .await
    .expect("move the old anchor away");
    run_matcher(&pool).await.expect("run 3").expect("a run");
    assert!(
        site_rows(&pool).await.iter().any(|site| site.0 == old_key),
        "the old anchor key is a current site again"
    );
    assert_eq!(
        alias_rows(&pool).await,
        vec![(
            old_key.clone(),
            first_target_key,
            "cluster_membership_changed".to_string(),
        )],
        "the existing alias is untouched while its source key is a real site"
    );

    // A lower-id cell joins the reappeared cluster, so the same old key
    // disappears again and must retarget instead of creating a second row.
    set_cell_sequence(&pool, 300).await;
    let new_anchor = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:retarget-d",
            "LTE",
            Some(9),
            Some((21.0, 52.6 + lat_offset(40.0))),
        ),
    )
    .await;
    let new_key = bts_matcher::cell_site_key(new_anchor);

    run_matcher(&pool).await.expect("run 4").expect("a run");
    assert!(
        !site_rows(&pool).await.iter().any(|site| site.0 == old_key),
        "the old key disappears again"
    );
    assert_eq!(
        alias_rows(&pool).await,
        vec![(old_key, new_key, "cluster_membership_changed".to_string(),)],
        "ON CONFLICT updates the same alias row to the new target"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cluster_matched_to_uke_does_not_create_a_uke_alias(pool: PgPool) {
    set_cell_sequence(&pool, 1_000).await;
    let first = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:uke-alias-a",
            "LTE",
            Some(9),
            Some((21.0, 52.2)),
        ),
    )
    .await;
    let second = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:uke-alias-b",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(40.0))),
        ),
    )
    .await;

    run_matcher(&pool).await.expect("run 1").expect("a run");
    let old_key = bts_matcher::cell_site_key(first.min(second));
    assert_eq!(member_count(&pool, &old_key, "OPENCELLID").await, 2);
    assert!(alias_rows(&pool).await.is_empty());

    // The cells later match a UKE permit: their site becomes a `uke:` key, so
    // the old `cell:` key must not alias a non-cell target.
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-UKE", "LTE", 52.2, 21.0).operator(plus, "ALIAS-UKE"),
    )
    .await;
    for cell_id in [first, second] {
        sqlx::query("UPDATE cell_sites SET mnc = 1 WHERE id = $1")
            .bind(cell_id)
            .execute(&pool)
            .await
            .expect("retarget the cell to a verified MNC");
    }

    run_matcher(&pool).await.expect("run 2").expect("a run");
    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1);
    assert!(sites[0].0.starts_with("uke:"));
    assert_eq!(sites[0].2, "MATCHED");
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 2);
    assert!(
        !sites.iter().any(|site| site.0 == old_key),
        "the old cell key is gone"
    );
    assert!(
        alias_rows(&pool).await.is_empty(),
        "a cell cluster that now matches UKE must not create a cell-to-uke alias"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn active_db_alias_matches_a_cell_with_an_otherwise_unknown_mnc(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-DB-A", "LTE", 52.2, 21.0).operator(orange, "ALIAS-DB-A"),
    )
    .await;
    insert_operator_alias(&pool, 260, 9, "orange", true).await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:db-alias",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1, "the aliased cell belongs to the UKE site");
    assert_eq!(sites[0].1, "orange");
    assert_eq!(sites[0].2, "MATCHED");
    assert_eq!(member_count(&pool, &sites[0].0, "UKE").await, 1);
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cell_without_db_alias_keeps_an_unknown_mnc_opencellid_only(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-DB-B", "LTE", 52.2, 21.0).operator(orange, "ALIAS-DB-B"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:no-db-alias",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 2, "one UKE site and one cell-only site");
    let uke = sites
        .iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("UKE site");
    assert_eq!(uke.2, "UKE_ONLY");
    let cell = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("cell-only site");
    assert_eq!(cell.1, "unknown");
    assert_eq!(cell.2, "OPENCELLID_ONLY");
    assert_eq!(member_count(&pool, &uke.0, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn active_db_alias_overrides_the_constant_mnc_map(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-DB-C", "LTE", 52.2, 21.0).operator(orange, "ALIAS-DB-C"),
    )
    .await;
    // The built-in map resolves MNC 1 as Plus. This alias deliberately remaps
    // it to Orange, so only the DB map can produce a match here.
    insert_operator_alias(&pool, 260, 1, "orange", true).await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:db-override",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].1, "orange", "the active DB alias wins");
    assert_eq!(sites[0].2, "MATCHED");
    assert_eq!(member_count(&pool, &sites[0].0, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn inactive_db_alias_falls_back_to_the_constant_mnc_map(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-DB-D", "LTE", 52.2, 21.0).operator(plus, "ALIAS-DB-D"),
    )
    .await;
    insert_operator_alias(&pool, 260, 1, "orange", false).await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:inactive-alias",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 1);
    assert_eq!(
        sites[0].1, "plus",
        "an inactive alias must not override the built-in map"
    );
    assert_eq!(sites[0].2, "MATCHED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn deleted_db_alias_falls_back_to_the_constant_mnc_map(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("ALIAS-DB-E", "LTE", 52.2, 21.0).operator(plus, "ALIAS-DB-E"),
    )
    .await;
    insert_operator_alias(&pool, 260, 1, "orange", true).await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:deleted-alias",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;

    // The active alias remaps MNC 1 to Orange, but there is no Orange UKE site,
    // so the cell stays OpenCelliD-only even though the built-in plus match
    // would succeed.
    run_matcher(&pool)
        .await
        .expect("first matcher run")
        .expect("a run");
    let first = site_rows(&pool).await;
    let cell = first
        .iter()
        .find(|site| site.0.starts_with("cell:"))
        .expect("an OpenCelliD-only cell site");
    assert_eq!(cell.1, "orange");
    assert_eq!(cell.2, "OPENCELLID_ONLY");

    sqlx::query("DELETE FROM bts_operator_mnc_aliases WHERE mcc = 260 AND mnc = 1")
        .execute(&pool)
        .await
        .expect("delete the DB alias");

    run_matcher(&pool)
        .await
        .expect("second matcher run")
        .expect("a run");
    let second = site_rows(&pool).await;
    assert_eq!(second.len(), 1, "the cell now matches the plus UKE site");
    assert_eq!(second[0].1, "plus");
    assert_eq!(second[0].2, "MATCHED");
    assert_eq!(member_count(&pool, &second[0].0, "OPENCELLID").await, 1);
}

async fn insert_override(
    pool: &PgPool,
    cell_site_id: i64,
    action: &str,
    target_site_key: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO bts_match_overrides (cell_site_id, action, target_site_key, reason)
         VALUES ($1, $2, $3, 'test decision')",
    )
    .bind(cell_site_id)
    .bind(action)
    .bind(target_site_key)
    .execute(pool)
    .await
    .expect("match override row");
}

async fn cell_member(pool: &PgPool, cell_site_id: i64) -> (String, String, i16) {
    sqlx::query_as(
        "SELECT site_key, match_method, confidence
         FROM bts_site_members WHERE cell_site_id = $1",
    )
    .bind(cell_site_id)
    .fetch_one(pool)
    .await
    .expect("cell member row")
}

async fn seed_ambiguous_pair(pool: &PgPool) -> (i32, i64) {
    let play = seed_operator(pool, "P4 sp. z o.o.").await;
    insert_uke(
        pool,
        &UkeSeed::new("OVR-A", "LTE", 52.2, 21.0).operator(play, "OVR-A"),
    )
    .await;
    insert_uke(
        pool,
        &UkeSeed::new("OVR-B", "LTE", 52.2 + lat_offset(50.0), 21.0).operator(play, "OVR-B"),
    )
    .await;
    let cell_id = insert_cell(
        pool,
        &CellSeed::new(
            "LTE:260:6:1:ovr",
            "LTE",
            Some(6),
            Some((21.0, 52.2 + lat_offset(25.0))),
        ),
    )
    .await;
    (play, cell_id)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn match_override_attaches_an_ambiguous_cell_to_the_chosen_uke_site(pool: PgPool) {
    let (play, cell_id) = seed_ambiguous_pair(&pool).await;
    let target_key =
        bts_matcher::uke_group_key(Some(play), Some("P4 sp. z o.o."), Some("OVR-A"), 52.2, 21.0);

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    let before = site_rows(&pool).await;
    let ambiguous = before
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("the cell starts ambiguous");
    assert_eq!(ambiguous.2, "AMBIGUOUS");

    insert_override(&pool, cell_id, "MATCH", Some(&target_key)).await;
    run_matcher(&pool)
        .await
        .expect("matcher run with override")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(
        sites.len(),
        2,
        "the override removes the standalone ambiguous site"
    );
    let matched = sites
        .iter()
        .find(|site| site.0 == target_key)
        .expect("the chosen UKE site");
    assert_eq!(matched.2, "MATCHED");
    assert_eq!(
        matched.4.as_deref(),
        Some("manual_override"),
        "the site is labelled as an admin manual override"
    );
    assert!(
        matched.3 >= 90 && matched.3 <= 99,
        "confidence {matched3} must stay within the derived 0-99 cap",
        matched3 = matched.3
    );
    let other = sites
        .iter()
        .find(|site| site.0.starts_with("uke:") && site.0 != target_key)
        .expect("the second UKE site");
    assert_eq!(other.2, "UKE_ONLY");
    assert_eq!(member_count(&pool, &other.0, "OPENCELLID").await, 0);

    let (member_site, member_method, member_confidence) = cell_member(&pool, cell_id).await;
    assert_eq!(member_site, target_key);
    assert_eq!(member_method, "manual_override");
    assert_eq!(
        member_confidence, matched.3,
        "the member confidence equals the site confidence"
    );
    assert_eq!(member_count(&pool, &target_key, "UKE").await, 1);
    assert_eq!(member_count(&pool, &target_key, "OPENCELLID").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn match_override_confidence_uses_the_true_north_distance(pool: PgPool) {
    let play = seed_operator(&pool, "P4 sp. z o.o.").await;
    let target_lat = 52.2 + lat_offset(5_000.0);
    insert_uke(
        &pool,
        &UkeSeed::new("OVR-FAR", "LTE", target_lat, 21.0).operator(play, "OVR-FAR"),
    )
    .await;
    let target_key = bts_matcher::uke_group_key(
        Some(play),
        Some("P4 sp. z o.o."),
        Some("OVR-FAR"),
        target_lat,
        21.0,
    );
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:6:1:far", "LTE", Some(6), Some((21.0, 52.2)))
            .range(500)
            .samples(30),
    )
    .await;
    insert_override(&pool, cell_id, "MATCH", Some(&target_key)).await;

    run_matcher(&pool)
        .await
        .expect("matcher run with a 5 km northward override")
        .expect("a run");

    let site = site_rows(&pool)
        .await
        .into_iter()
        .find(|site| site.0 == target_key)
        .expect("the chosen UKE site");
    assert_eq!(site.2, "MATCHED");
    assert_eq!(site.4.as_deref(), Some("manual_override"));
    assert_eq!(
        site.3, 0,
        "5 km due north with a 500 m range must clamp confidence to 0, got {}",
        site.3
    );

    let (_, method, confidence) = cell_member(&pool, cell_id).await;
    assert_eq!(method, "manual_override");
    assert_eq!(
        confidence, 0,
        "the member uses the same true-distance score"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mixed_manual_and_automatic_members_keep_the_automatic_site_label(pool: PgPool) {
    let play = seed_operator(&pool, "P4 sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("OVR-MIX", "LTE", 52.2, 21.0).operator(play, "OVR-MIX"),
    )
    .await;
    let target_key = bts_matcher::uke_group_key(
        Some(play),
        Some("P4 sp. z o.o."),
        Some("OVR-MIX"),
        52.2,
        21.0,
    );

    let manual_cell = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:6:1:mix-manual",
            "LTE",
            Some(6),
            Some((21.0, 52.2 + lat_offset(10.0))),
        )
        .range(500)
        .samples(30),
    )
    .await;
    let automatic_cell = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:6:1:mix-auto",
            "LTE",
            Some(6),
            Some((21.0, 52.2 + lat_offset(20.0))),
        )
        .range(500)
        .samples(30),
    )
    .await;
    insert_override(&pool, manual_cell, "MATCH", Some(&target_key)).await;

    run_matcher(&pool)
        .await
        .expect("matcher run with mixed manual and automatic members")
        .expect("a run");

    let site = site_rows(&pool)
        .await
        .into_iter()
        .find(|site| site.0 == target_key)
        .expect("the mixed UKE site");
    assert_eq!(site.2, "MATCHED");
    assert_eq!(
        site.4.as_deref(),
        Some("operator_tech_distance"),
        "a group with an automatic member is not labelled wholly manual"
    );
    assert_eq!(
        member_count(&pool, &target_key, "OPENCELLID").await,
        2,
        "both cells attach to the same UKE site"
    );

    let (_, manual_method, _) = cell_member(&pool, manual_cell).await;
    assert_eq!(manual_method, "manual_override");
    let (_, automatic_method, _) = cell_member(&pool, automatic_cell).await;
    assert_eq!(automatic_method, "operator_tech_distance");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn leave_cell_only_override_removes_ambiguity_without_a_uke_match(pool: PgPool) {
    let (_play, cell_id) = seed_ambiguous_pair(&pool).await;
    insert_override(&pool, cell_id, "LEAVE_CELL_ONLY", None).await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(sites.len(), 3, "two UKE sites and one cell-only site");
    assert!(
        sites.iter().all(|site| site.2 != "AMBIGUOUS"),
        "LEAVE_CELL_ONLY must never leave the cell ambiguous"
    );
    let cell_site = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("the cell keeps its own OpenCelliD-only site");
    assert_eq!(cell_site.2, "OPENCELLID_ONLY");
    assert_eq!(cell_site.4.as_deref(), Some("cell_cluster"));
    for site in sites.iter().filter(|site| site.0.starts_with("uke:")) {
        assert_eq!(site.2, "UKE_ONLY");
        assert_eq!(
            member_count(&pool, &site.0, "OPENCELLID").await,
            0,
            "a LEAVE_CELL_ONLY cell is never attached to a UKE site"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn revoked_override_restores_the_normal_ambiguous_result(pool: PgPool) {
    let (play, cell_id) = seed_ambiguous_pair(&pool).await;
    let target_key =
        bts_matcher::uke_group_key(Some(play), Some("P4 sp. z o.o."), Some("OVR-A"), 52.2, 21.0);
    insert_override(&pool, cell_id, "MATCH", Some(&target_key)).await;

    run_matcher(&pool)
        .await
        .expect("matcher run")
        .expect("a run");
    assert_eq!(
        site_rows(&pool)
            .await
            .iter()
            .find(|site| site.0 == target_key)
            .expect("the matched site")
            .2,
        "MATCHED"
    );

    sqlx::query("UPDATE bts_match_overrides SET revoked_at = now() WHERE cell_site_id = $1")
        .bind(cell_id)
        .execute(&pool)
        .await
        .expect("revoke the override");

    run_matcher(&pool)
        .await
        .expect("matcher run after revoke")
        .expect("a run");

    let sites = site_rows(&pool).await;
    assert_eq!(
        sites.len(),
        3,
        "the revoked override restores the ambiguous standalone site"
    );
    let ambiguous = sites
        .iter()
        .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
        .expect("the ambiguous cell site");
    assert_eq!(ambiguous.2, "AMBIGUOUS");
    assert_eq!(member_count(&pool, &target_key, "OPENCELLID").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn missing_or_incompatible_override_targets_are_skipped(pool: PgPool) {
    let (_play, cell_id) = seed_ambiguous_pair(&pool).await;
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("OVR-ORG", "LTE", 52.6, 21.5).operator(orange, "OVR-ORG"),
    )
    .await;
    let other_operator_key = bts_matcher::uke_group_key(
        Some(orange),
        Some("Orange Polska"),
        Some("OVR-ORG"),
        52.6,
        21.5,
    );

    // A target that does not exist in the current UKE groups is skipped.
    insert_override(&pool, cell_id, "MATCH", Some("uke:ffffffffffffffff")).await;
    run_matcher(&pool)
        .await
        .expect("matcher run with a missing target")
        .expect("a run");
    assert_eq!(
        site_rows(&pool)
            .await
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("the cell keeps its ambiguous site")
            .2,
        "AMBIGUOUS",
        "a missing target must not crash the rebuild nor attach the cell"
    );

    // A target of another operator violates the operator policy and is skipped.
    sqlx::query("DELETE FROM bts_match_overrides WHERE cell_site_id = $1")
        .bind(cell_id)
        .execute(&pool)
        .await
        .expect("replace the override");
    insert_override(&pool, cell_id, "MATCH", Some(&other_operator_key)).await;
    run_matcher(&pool)
        .await
        .expect("matcher run with an incompatible target")
        .expect("a run");
    let sites = site_rows(&pool).await;
    assert_eq!(
        sites
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("the cell keeps its ambiguous site")
            .2,
        "AMBIGUOUS",
        "an operator-incompatible target must fall back to the normal result"
    );
    assert_eq!(
        member_count(&pool, &other_operator_key, "OPENCELLID").await,
        0,
        "the incompatible target never gains the cell"
    );

    // A same-operator target whose live technology is isolated (GSM-R never
    // matches LTE) violates the technology policy and is skipped the same way.
    sqlx::query("DELETE FROM bts_match_overrides WHERE cell_site_id = $1")
        .bind(cell_id)
        .execute(&pool)
        .await
        .expect("replace the override");
    let play = seed_operator(&pool, "P4 sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("OVR-GSMR", "GSM-R", 52.7, 21.6).operator(play, "OVR-GSMR"),
    )
    .await;
    let gsmr_key = bts_matcher::uke_group_key(
        Some(play),
        Some("P4 sp. z o.o."),
        Some("OVR-GSMR"),
        52.7,
        21.6,
    );
    insert_override(&pool, cell_id, "MATCH", Some(&gsmr_key)).await;
    run_matcher(&pool)
        .await
        .expect("matcher run with a technology-incompatible target")
        .expect("a run");
    assert_eq!(
        site_rows(&pool)
            .await
            .iter()
            .find(|site| site.0 == bts_matcher::cell_site_key(cell_id))
            .expect("the cell keeps its ambiguous site")
            .2,
        "AMBIGUOUS",
        "a technology-incompatible target must fall back to the normal result"
    );
    assert_eq!(
        member_count(&pool, &gsmr_key, "OPENCELLID").await,
        0,
        "the GSM-R target never gains the LTE cell"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn match_override_is_idempotent_across_rebuilds(pool: PgPool) {
    let (play, cell_id) = seed_ambiguous_pair(&pool).await;
    let target_key =
        bts_matcher::uke_group_key(Some(play), Some("P4 sp. z o.o."), Some("OVR-A"), 52.2, 21.0);
    insert_override(&pool, cell_id, "MATCH", Some(&target_key)).await;

    run_matcher(&pool).await.expect("run 1").expect("a run");
    let first_keys: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("first site keys");
    let first_members = total_member_count(&pool).await;

    run_matcher(&pool).await.expect("run 2").expect("a run");
    let second_keys: Vec<String> =
        sqlx::query_scalar("SELECT site_key FROM bts_sites ORDER BY site_key")
            .fetch_all(&pool)
            .await
            .expect("second site keys");
    let second_members = total_member_count(&pool).await;

    assert_eq!(
        first_keys, second_keys,
        "overrides are stable across rebuilds"
    );
    assert_eq!(first_members, second_members);
    let (member_site, member_method, _) = cell_member(&pool, cell_id).await;
    assert_eq!(member_site, target_key);
    assert_eq!(
        member_method, "manual_override",
        "the manual method survives the second rebuild"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn override_applies_under_the_least_privilege_role(pool: PgPool) {
    let (play, cell_id) = seed_ambiguous_pair(&pool).await;
    let target_key =
        bts_matcher::uke_group_key(Some(play), Some("P4 sp. z o.o."), Some("OVR-A"), 52.2, 21.0);
    insert_override(&pool, cell_id, "MATCH", Some(&target_key)).await;

    let options = pool.connect_options().clone();
    let role_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|connection, _metadata| {
            Box::pin(async move {
                sqlx::query("SET ROLE rf_bts_matcher")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with((*options).clone())
        .await
        .expect("a pool running as rf_bts_matcher");

    let policy = load_policy(&pool, bts_matcher::SOURCE)
        .await
        .expect("BTS_MATCH policy");
    bts_matcher::run(&role_pool, &policy)
        .await
        .expect("the matcher role can read active overrides and rebuild")
        .expect("a run");

    let sites = site_rows(&pool).await;
    let matched = sites
        .iter()
        .find(|site| site.0 == target_key)
        .expect("the chosen UKE site");
    assert_eq!(matched.2, "MATCHED");
    assert_eq!(matched.4.as_deref(), Some("manual_override"));
}

#[derive(Debug, sqlx::FromRow)]
struct SiteEventRow {
    event_type: String,
    site_key: String,
    match_state: String,
    match_method: Option<String>,
    summary: serde_json::Value,
    location_is_null: bool,
}

async fn site_event_rows(pool: &PgPool) -> Vec<SiteEventRow> {
    sqlx::query_as(
        "SELECT event_type, site_key, match_state, match_method, summary,
                location IS NULL AS location_is_null
           FROM bts_site_events
          ORDER BY site_key, event_type",
    )
    .fetch_all(pool)
    .await
    .expect("BTS site event rows")
}

async fn site_event_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM bts_site_events")
        .fetch_one(pool)
        .await
        .expect("BTS site event count")
}

async fn site_event_ids(pool: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT id FROM bts_site_events ORDER BY id")
        .fetch_all(pool)
        .await
        .expect("BTS site event ids")
}

async fn insert_site_event(pool: &PgPool, site_key: &str, created_at: DateTime<Utc>) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO bts_site_events
             (event_type, site_key, operator_key, match_state, confidence,
              match_method, summary, created_at)
         VALUES ('BTS_NEW', $1, 'orange', 'UKE_ONLY', 100, 'uke_only',
                 '{}'::jsonb, $2)
         RETURNING id",
    )
    .bind(site_key)
    .bind(created_at)
    .fetch_one(pool)
    .await
    .expect("manual BTS site event")
}

const EVENT_SUMMARY_KEYS: [&str; 12] = [
    "location_delta_m",
    "new_confidence",
    "new_match_method",
    "new_match_state",
    "new_member_count",
    "new_operator_key",
    "old_confidence",
    "old_match_method",
    "old_match_state",
    "old_member_count",
    "old_operator_key",
    "previous_site_key",
];

fn assert_summary_shape(summary: &serde_json::Value) {
    let object = summary.as_object().expect("summary is a JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys, EVENT_SUMMARY_KEYS,
        "summary carries exactly the sanitized diff fields"
    );
    for forbidden in ["raw", "payload", "url"] {
        assert!(
            !object.contains_key(forbidden),
            "summary must not contain {forbidden}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn initial_snapshot_is_baselined_and_unchanged_runs_emit_zero_events(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-BASE", "LTE", 52.2, 21.0).operator(orange, "EVT-BASE"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:evt-base",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(400.0))),
        ),
    )
    .await;

    run_matcher(&pool)
        .await
        .expect("first matcher run")
        .expect("a run");
    assert_eq!(
        site_event_count(&pool).await,
        0,
        "the initial snapshot is baselined without an event flood"
    );
    assert_eq!(
        site_rows(&pool).await.len(),
        2,
        "the baseline still rebuilds the derived sites"
    );

    run_matcher(&pool)
        .await
        .expect("second matcher run")
        .expect("a run");
    assert_eq!(
        site_event_count(&pool).await,
        0,
        "an unchanged run writes zero events"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_new_site_after_baseline_emits_one_new_event(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-NEW-A", "LTE", 52.2, 21.0).operator(orange, "EVT-NEW-A"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:evt-new",
            "LTE",
            Some(9),
            Some((21.0, 52.2 + lat_offset(400.0))),
        ),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);

    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-NEW-B", "LTE", 52.7, 21.6).operator(plus, "EVT-NEW-B"),
    )
    .await;
    let new_key = bts_matcher::uke_group_key(
        Some(plus),
        Some("Polkomtel sp. z o.o."),
        Some("EVT-NEW-B"),
        52.7,
        21.6,
    );

    let before_network = table_fingerprint(&pool, "network_sites").await;
    let before_cells = table_fingerprint(&pool, "cell_sites").await;

    run_matcher(&pool)
        .await
        .expect("matcher run with a new UKE site")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1, "exactly one new site appears");
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_NEW");
    assert_eq!(event.site_key, new_key);
    assert_eq!(event.match_state, "UKE_ONLY");
    assert_eq!(event.match_method.as_deref(), Some("uke_only"));
    assert!(!event.location_is_null, "the new permit has a point");
    assert_summary_shape(&event.summary);
    assert_eq!(event.summary["previous_site_key"], serde_json::Value::Null);
    assert_eq!(event.summary["old_match_state"], serde_json::Value::Null);
    assert_eq!(event.summary["new_match_state"], "UKE_ONLY");

    assert_eq!(
        table_fingerprint(&pool, "network_sites").await,
        before_network,
        "the event writer never writes network_sites"
    );
    assert_eq!(
        table_fingerprint(&pool, "cell_sites").await,
        before_cells,
        "the event writer never writes cell_sites"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn match_state_change_emits_match_changed_not_changed(pool: PgPool) {
    let orange = seed_operator(&pool, "Orange Polska").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-STATE", "LTE", 52.2, 21.0).operator(orange, "EVT-STATE"),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);

    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:3:1:evt-state",
            "LTE",
            Some(3),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500)
        .samples(50),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run with a matching cell")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1, "the matched site is one changed site");
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_MATCH_CHANGED");
    assert_eq!(event.match_state, "MATCHED");
    assert!(
        events.iter().all(|row| row.event_type != "BTS_CHANGED"),
        "BTS_MATCH_CHANGED takes precedence over BTS_CHANGED"
    );
    assert_eq!(event.summary["old_match_state"], "UKE_ONLY");
    assert_eq!(event.summary["new_match_state"], "MATCHED");
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn member_count_change_emits_changed(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-MEMBER-A", "LTE", 52.2, 21.0).operator(plus, "EVT-MEMBER"),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);

    insert_uke(
        &pool,
        &UkeSeed::new("EVT-MEMBER-B", "NR", 52.2, 21.0).operator(plus, "EVT-MEMBER"),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run with a second band")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_CHANGED");
    assert_eq!(event.summary["old_member_count"], 1);
    assert_eq!(event.summary["new_member_count"], 2);
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn confidence_change_of_at_least_five_emits_changed(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-CONF", "LTE", 52.2, 21.0).operator(plus, "EVT-CONF"),
    )
    .await;
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:1:1:evt-conf", "LTE", Some(1), Some((21.0, 52.2))).range(500),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    let baseline = site_rows(&pool)
        .await
        .into_iter()
        .find(|site| site.0.starts_with("uke:"))
        .expect("the matched UKE site");
    assert_eq!(baseline.2, "MATCHED");
    assert_eq!(baseline.3, 99);

    sqlx::query(
        "UPDATE cell_sites
         SET location = ST_SetSRID(ST_MakePoint(21.0, $2), 4326)::geography
         WHERE id = $1",
    )
    .bind(cell_id)
    .bind(52.2 + lat_offset(200.0))
    .execute(&pool)
    .await
    .expect("move the cell 200 m away");

    run_matcher(&pool)
        .await
        .expect("matcher run after the move")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_CHANGED");
    assert_eq!(event.match_state, "MATCHED");
    assert_eq!(
        event.match_method.as_deref(),
        Some("operator_tech_distance"),
        "the match method is unchanged, so this is not BTS_MATCH_CHANGED"
    );
    let old_confidence = event.summary["old_confidence"]
        .as_i64()
        .expect("old confidence");
    let new_confidence = event.summary["new_confidence"]
        .as_i64()
        .expect("new confidence");
    assert!(
        (new_confidence - old_confidence).abs() >= 5,
        "confidence moved by {old_confidence} -> {new_confidence}"
    );
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn location_move_over_one_hundred_metres_emits_changed(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    let network_site_id = insert_uke(
        &pool,
        &UkeSeed::new("EVT-LOC", "LTE", 52.2, 21.0).operator(plus, "EVT-LOC"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:evt-loc",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);

    sqlx::query(
        "UPDATE network_sites
         SET location = ST_SetSRID(ST_MakePoint(21.0, $2), 4326)::geography
         WHERE id = $1",
    )
    .bind(network_site_id)
    .bind(52.2 + lat_offset(150.0))
    .execute(&pool)
    .await
    .expect("move the UKE permit 150 m north");

    run_matcher(&pool)
        .await
        .expect("matcher run after the UKE move")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_CHANGED");
    assert_eq!(event.match_state, "MATCHED");
    assert_eq!(
        event.match_method.as_deref(),
        Some("operator_tech_distance"),
        "the cell stays inside the matcher radius, so this is not BTS_MATCH_CHANGED"
    );
    let delta = event.summary["location_delta_m"]
        .as_i64()
        .expect("a location delta");
    assert!(delta >= 150, "the site moved {delta} m");
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cluster_key_move_through_the_alias_emits_one_changed_event(pool: PgPool) {
    set_cell_sequence(&pool, 1_000).await;
    let inactive_lower_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:evt-alias-low",
            "LTE",
            Some(9),
            Some((21.0, 52.2)),
        ),
    )
    .await;
    sqlx::query("UPDATE cell_sites SET active = false WHERE id = $1")
        .bind(inactive_lower_id)
        .execute(&pool)
        .await
        .expect("keep the lower-id cell inactive");
    let active_higher_id = insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:9:1:evt-alias-high",
            "LTE",
            Some(9),
            Some((21.0, 52.2)),
        ),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");

    let old_key = bts_matcher::cell_site_key(active_higher_id);
    assert!(
        site_rows(&pool).await.iter().any(|site| site.0 == old_key),
        "the active higher-id cell anchors the baseline cluster"
    );

    sqlx::query("UPDATE cell_sites SET active = true WHERE id = $1")
        .bind(inactive_lower_id)
        .execute(&pool)
        .await
        .expect("activate the lower-id cell");
    let new_key = bts_matcher::cell_site_key(inactive_lower_id);

    run_matcher(&pool)
        .await
        .expect("matcher run after the anchor move")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1, "the alias continuation is one event");
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_CHANGED");
    assert_eq!(event.site_key, new_key);
    assert_eq!(event.summary["previous_site_key"], old_key);
    assert!(
        events
            .iter()
            .all(|row| row.event_type != "BTS_NEW" && row.event_type != "BTS_EXPIRED"),
        "an aliased cluster move is neither new nor expired"
    );
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_disappearing_cluster_emits_expired_with_its_old_location(pool: PgPool) {
    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:evt-expire", "LTE", Some(9), Some((21.0, 52.2))),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("baseline run")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);

    sqlx::query("UPDATE cell_sites SET active = false WHERE id = $1")
        .bind(cell_id)
        .execute(&pool)
        .await
        .expect("deactivate the only cell");
    run_matcher(&pool)
        .await
        .expect("matcher run with no active cells")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_EXPIRED");
    assert_eq!(event.site_key, bts_matcher::cell_site_key(cell_id));
    assert_eq!(event.match_state, "OPENCELLID_ONLY");
    assert!(
        !event.location_is_null,
        "the expired event keeps the old point"
    );
    assert_summary_shape(&event.summary);
    assert_eq!(event.summary["new_match_state"], serde_json::Value::Null);
    assert_eq!(event.summary["old_match_state"], "OPENCELLID_ONLY");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_site_without_location_emits_an_event_with_null_location(pool: PgPool) {
    run_matcher(&pool)
        .await
        .expect("baseline run on an empty layer")
        .expect("a run");
    assert_eq!(site_event_count(&pool).await, 0);
    assert!(site_rows(&pool).await.is_empty());

    let cell_id = insert_cell(
        &pool,
        &CellSeed::new("LTE:260:9:1:evt-null", "LTE", Some(9), None),
    )
    .await;
    run_matcher(&pool)
        .await
        .expect("matcher run with a null-location cell")
        .expect("a run");

    let events = site_event_rows(&pool).await;
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, "BTS_NEW");
    assert_eq!(event.site_key, bts_matcher::cell_site_key(cell_id));
    assert!(
        event.location_is_null,
        "a site without a point keeps a null event location"
    );
    assert_summary_shape(&event.summary);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn retention_prunes_only_events_at_or_below_the_watchdog_cursor(pool: PgPool) {
    let now = Utc::now();
    let event_a = insert_site_event(
        &pool,
        "uke:0000000000000001",
        now - chrono::Duration::days(31),
    )
    .await;
    let event_b = insert_site_event(
        &pool,
        "uke:0000000000000002",
        now - chrono::Duration::days(31),
    )
    .await;
    let event_c = insert_site_event(
        &pool,
        "uke:0000000000000003",
        now - chrono::Duration::hours(1),
    )
    .await;
    sqlx::query("UPDATE alert_scan_state SET last_id = $1 WHERE stream = 'bts_site_events'")
        .bind(event_a)
        .execute(&pool)
        .await
        .expect("set the watchdog cursor to the first old event");

    run_matcher(&pool)
        .await
        .expect("matcher run on the empty layer")
        .expect("a run");

    assert_eq!(
        site_event_ids(&pool).await,
        vec![event_b, event_c],
        "retention deletes only old events the watchdog has consumed"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn retention_keeps_old_events_when_the_cursor_is_missing(pool: PgPool) {
    let old_event = insert_site_event(
        &pool,
        "uke:0000000000000004",
        Utc::now() - chrono::Duration::days(31),
    )
    .await;
    sqlx::query("DELETE FROM alert_scan_state WHERE stream = 'bts_site_events'")
        .execute(&pool)
        .await
        .expect("remove the watchdog cursor");
    let cursor_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM alert_scan_state WHERE stream = 'bts_site_events'",
    )
    .fetch_one(&pool)
    .await
    .expect("watchdog cursor count");
    assert_eq!(cursor_rows, 0, "the fixture must have no cursor row");

    run_matcher(&pool)
        .await
        .expect("matcher run on the empty layer")
        .expect("a run");

    assert_eq!(
        site_event_ids(&pool).await,
        vec![old_event],
        "retention must delete nothing when the watchdog cursor is missing"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn matcher_skips_events_when_the_table_is_missing(pool: PgPool) {
    let plus = seed_operator(&pool, "Polkomtel sp. z o.o.").await;
    insert_uke(
        &pool,
        &UkeSeed::new("EVT-MISSING", "LTE", 52.2, 21.0).operator(plus, "EVT-MISSING"),
    )
    .await;
    insert_cell(
        &pool,
        &CellSeed::new(
            "LTE:260:1:1:evt-missing",
            "LTE",
            Some(1),
            Some((21.0, 52.2 + lat_offset(50.0))),
        )
        .range(500),
    )
    .await;
    sqlx::query("DROP TABLE bts_site_events")
        .execute(&pool)
        .await
        .expect("drop the event table to emulate an older schema");

    let stats = run_matcher(&pool)
        .await
        .expect("the rebuild still succeeds without the event table")
        .expect("a run");
    assert_eq!(stats.changed, 3, "one site plus two members are rebuilt");
    assert_eq!(site_rows(&pool).await.len(), 1);
}
