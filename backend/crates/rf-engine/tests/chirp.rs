use rf_engine::chirp::{ChirpRow, chirp_csv};

#[test]
fn chirp_csv_has_expected_header_and_row() {
    let csv = chirp_csv(&[ChirpRow {
        location: 1,
        name: "Warszawa, Centrum".to_string(),
        frequency_hz: 145_500_000,
        duplex: Some('-'),
        offset_hz: Some(600_000),
        mode: "FM".to_string(),
        comment: Some("RRL; Warszawa".to_string()),
    }])
    .unwrap();

    let mut lines = csv.lines();
    assert_eq!(
        lines.next().unwrap(),
        "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,DtcsCode,DtcsPolarity,Mode,TStep,Skip,Comment,URCALL,RPT1CALL,RPT2CALL,DVCODE"
    );
    assert_eq!(
        lines.next().unwrap(),
        "1,\"Warszawa, Centrum\",145.500000,-,0.600000,,88.5,88.5,023,NN,FM,5.00,,\"RRL; Warszawa\",,,,"
    );
}
