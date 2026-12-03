use worker_runtime::sources::radioid::{parse_csv, upsert};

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
