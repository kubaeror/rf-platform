use std::io::Write;

use worker_runtime::sources::repeaterbook::{Repeater, parse, upsert};

#[test]
fn parses_csv_mhz_rows_and_skips_invalid_ones() {
    let csv = b"callsign,frequency,input_frequency,ctcss,mode,name,location,latitude,longitude\n\
SQ1ABC,145.500,145.100,88.5,FM,SQ1ABC repeater,Szczecin,53.4285,14.5528\n\
BAD,0,,,,,,,,\n";
    let report = parse(csv, "repeaters.csv").unwrap();
    assert_eq!(report.repeaters.len(), 1);
    assert_eq!(report.skipped, 1);
    let r = &report.repeaters[0];
    assert_eq!(r.callsign, "SQ1ABC");
    assert_eq!(r.freq_tx_hz, 145_500_000);
    assert_eq!(r.freq_rx_hz, Some(145_100_000));
    assert_eq!(r.ctcss_hz, Some(88.5));
    assert_eq!(r.lat, Some(53.4285));
}

#[test]
fn parses_json_array_and_wrapped_object() {
    let json = br#"[{"callsign":"SQ2XYZ","frequency":"433.500","mode":"FM","latitude":52.2,"longitude":21.0}]"#;
    let report = parse(json, "repeaters.json").unwrap();
    assert_eq!(report.repeaters.len(), 1);
    assert_eq!(report.repeaters[0].freq_tx_hz, 433_500_000);

    let wrapped = br#"{"repeaters":[{"callsign":"SQ3ABC","frequency_hz":145500000}]}"#;
    let report = parse(wrapped, "repeaters.json").unwrap();
    assert_eq!(report.repeaters[0].freq_tx_hz, 145_500_000);
}

#[test]
fn parses_zip_containing_one_csv() {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("calls.csv", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer
        .write_all(b"callsign,frequency\nSQ4ABC,439.000\n")
        .unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    let report = parse(&bytes, "repeaters.zip").unwrap();
    assert_eq!(report.repeaters.len(), 1);
    assert_eq!(report.repeaters[0].freq_tx_hz, 439_000_000);
}

#[test]
fn parse_frequency_distinguishes_hz_from_mhz() {
    let hz = parse(b"callsign,frequency\nSQ5ABC,145500000\n", "a.csv").unwrap();
    assert_eq!(hz.repeaters[0].freq_tx_hz, 145_500_000);
    for bad in ["0", "-1", "NaN", "not-a-number"] {
        let input = format!("callsign,frequency\nSQ6ABC,{bad}\n");
        let report = parse(input.as_bytes(), "a.csv").unwrap();
        assert!(report.repeaters.is_empty(), "{bad} must be skipped");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_is_idempotent_and_rolls_back_on_bad_row(pool: sqlx::PgPool) {
    let rows = vec![
        Repeater {
            external_id: "SQ1ABC:145500000".into(),
            callsign: "SQ1ABC".into(),
            name: Some("SQ1ABC repeater".into()),
            location: Some("Szczecin".into()),
            lat: Some(53.4285),
            lon: Some(14.5528),
            freq_tx_hz: 145_500_000,
            freq_rx_hz: Some(145_100_000),
            ctcss_hz: Some(88.5),
            mode: Some("FM".into()),
        },
        Repeater {
            external_id: "SQ2XYZ:433500000".into(),
            callsign: "SQ2XYZ".into(),
            name: None,
            location: None,
            lat: None,
            lon: None,
            freq_tx_hz: 433_500_000,
            freq_rx_hz: None,
            ctcss_hz: None,
            mode: Some("FM".into()),
        },
    ];

    let stats = upsert(&pool, &rows, "RepeaterBook terms", "RepeaterBook")
        .await
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM external_site_channels)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2));

    let stats = upsert(&pool, &rows, "RepeaterBook terms", "RepeaterBook")
        .await
        .unwrap();
    assert_eq!(stats.seen, 2);
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM external_site_channels)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2), "re-upload must update, not duplicate");

    let mut bad = rows.clone();
    bad.push(Repeater {
        external_id: "BAD:1".into(),
        callsign: "BAD".into(),
        name: None,
        location: None,
        lat: None,
        lon: None,
        freq_tx_hz: -1,
        freq_rx_hz: None,
        ctcss_hz: None,
        mode: None,
    });
    assert!(
        upsert(&pool, &bad, "RepeaterBook terms", "RepeaterBook")
            .await
            .is_err()
    );
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites),
                (SELECT count(*) FROM external_site_channels)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2), "failed upsert must roll back completely");
}

#[test]
fn frequency_band_rejects_absurd_values_but_accepts_23cm_and_13cm() {
    let csv = b"callsign,frequency\nA,1296.000\nB,2400\nC,1e12\nD,0.001\n";
    let report = parse(csv, "bands.csv").unwrap();
    assert_eq!(report.repeaters.len(), 2);
    assert_eq!(report.repeaters[0].freq_tx_hz, 1_296_000_000);
    assert_eq!(report.repeaters[1].freq_tx_hz, 2_400_000_000);
    assert_eq!(report.skipped, 2);

    let hz_too_low = parse(b"callsign,frequency_hz\nA,1000\n", "hz.csv").unwrap();
    assert!(hz_too_low.repeaters.is_empty(), "1 kHz is not plausible");
    let hz_valid = parse(b"callsign,frequency_hz\nA,145500000\n", "hz.csv").unwrap();
    assert_eq!(hz_valid.repeaters[0].freq_tx_hz, 145_500_000);
}

#[test]
fn numeric_json_id_wins_over_the_fallback_identity() {
    let json = br#"[{"id":12345,"callsign":"SQ2XYZ","frequency":"433.500"}]"#;
    let report = parse(json, "repeaters.json").unwrap();
    assert_eq!(report.repeaters[0].external_id, "12345");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numeric_json_id_stays_stable_when_frequency_changes(pool: sqlx::PgPool) {
    let before = parse(
        br#"[{"id":12345,"callsign":"SQ2XYZ","frequency":"433.500"}]"#,
        "repeaters.json",
    )
    .unwrap();
    upsert(&pool, &before.repeaters, "terms", "attribution")
        .await
        .unwrap();

    let after = parse(
        br#"[{"id":12345,"callsign":"SQ2XYZ","frequency":"433.600"}]"#,
        "repeaters.json",
    )
    .unwrap();
    upsert(&pool, &after.repeaters, "terms", "attribution")
        .await
        .unwrap();

    let (sites, freq): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites WHERE source = 'REPEATERBOOK'),
                (SELECT freq_tx_hz FROM external_site_channels LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sites, 1);
    assert_eq!(freq, 433_600_000);
}
