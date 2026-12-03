use worker_runtime::sources::radioid::{parse_csv, upsert, upsert_with_options};

#[test]
fn parses_radioid_headers_and_skips_bad_ids() {
    let csv = b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n\
1023007,VA3BOC,Hans,,Cornwall,Ontario,Canada\n\
0,BAD,,,,\n\
1023008,VE3JMR,Mark,,Niagara Falls,Ontario,Canada\n";
    let report = parse_csv(csv).unwrap();
    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.skipped, 1);
    assert_eq!(report.entries[0].dmr_id, 1_023_007);
    assert_eq!(report.entries[0].callsign, "VA3BOC");
    assert_eq!(report.entries[0].name.as_deref(), Some("Hans"));
    assert_eq!(report.entries[0].country.as_deref(), Some("Canada"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_is_idempotent_and_updates_names(pool: sqlx::PgPool) {
    let first =
        parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,Old,,PL\n").unwrap();
    let stats = upsert(&pool, &first.entries).await.unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);

    let second =
        parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,New,,PL\n").unwrap();
    upsert(&pool, &second.entries).await.unwrap();
    let (count, name): (i64, Option<String>) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM callsign_directory WHERE source = 'RADIOID'),
                (SELECT name FROM callsign_directory WHERE source = 'RADIOID' AND dmr_id = 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(name.as_deref(), Some("New"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_ids_keep_the_last_row_and_bad_rows_roll_back(pool: sqlx::PgPool) {
    let report = parse_csv(
        b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,Old,,PL\n1,BBB,New,,PL\n",
    )
    .unwrap();
    let stats = upsert(&pool, &report.entries).await.unwrap();
    assert_eq!(stats.seen, 1);
    let (count, callsign): (i64, String) =
        sqlx::query_as("SELECT count(*), max(callsign) FROM callsign_directory")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(callsign, "BBB");

    let mut bad = report.entries;
    bad.push(worker_runtime::sources::radioid::RadioIdEntry {
        dmr_id: -1,
        callsign: "BAD".into(),
        name: None,
        country: None,
    });
    assert!(upsert(&pool, &bad).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1, "failed upsert must roll back");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_removes_ids_missing_from_a_full_snapshot(pool: sqlx::PgPool) {
    let first =
        parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,,,PL\n2,BBB,,,PL\n")
            .unwrap();
    upsert_with_options(&pool, &first.entries, 1).await.unwrap();

    let second =
        parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,,,PL\n").unwrap();
    upsert_with_options(&pool, &second.entries, 1)
        .await
        .unwrap();

    let (count, dmr): (i64, i64) =
        sqlx::query_as("SELECT count(*), max(dmr_id) FROM callsign_directory")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(dmr, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_requires_half_the_existing_directory_and_stays_in_source(pool: sqlx::PgPool) {
    let four = parse_csv(
        b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,,,PL\n2,BBB,,,PL\n3,CCC,,,PL\n4,DDD,,,PL\n",
    )
    .unwrap();
    upsert_with_options(&pool, &four.entries, 1).await.unwrap();
    sqlx::query(
        "INSERT INTO callsign_directory (source, dmr_id, callsign) VALUES ('OTHER', 1, 'ZZZ')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let one = parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,,,PL\n").unwrap();
    upsert_with_options(&pool, &one.entries, 1).await.unwrap();
    let radioid: i64 =
        sqlx::query_scalar("SELECT count(*) FROM callsign_directory WHERE source = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(radioid, 4, "a sub-half snapshot must not prune");

    let two =
        parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,,,PL\n2,BBB,,,PL\n")
            .unwrap();
    upsert_with_options(&pool, &two.entries, 1).await.unwrap();
    let (radioid, other): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM callsign_directory WHERE source = 'RADIOID'),
                (SELECT count(*) FROM callsign_directory WHERE source = 'OTHER')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(radioid, 2);
    assert_eq!(other, 1, "prune must not touch other sources");
}
