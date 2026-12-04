use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use worker_runtime::sources::uke_telecom_operators::{Operator, parse_csv, upsert};

const HEADERS: [&str; 23] = [
    "nr_pt",
    "data_wpisu_do_rejestru",
    "data_wykreslenia_z_rejestru",
    "nazwa_pt",
    "nip",
    "forma_prawna",
    "kraj",
    "wojewodztwo",
    "powiat",
    "gmina",
    "kod_pocztowy",
    "miejscowosc",
    "ulica",
    "nr_domu",
    "nr_lokalu",
    "dzialalnosci_uslugi",
    "dzialalnosci_sieci",
    "obszar_dzialalnosci",
    "adres_strony_www",
    "planowana_data_rozpoczecia_dzialalnosci",
    "planowana_data_zakonczenia_dzialalnosci",
    "data_wplywu_wniosku_o_wpis",
    "dzialalnosc_prawo_telekomunikacyjne",
];

const MOBILE_NETWORK: &str = "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G)";

/// Builds a full 23-column row, overriding only the named columns.
fn row(overrides: &[(&str, &str)]) -> Vec<String> {
    let mut values = vec![String::new(); HEADERS.len()];
    for (name, value) in overrides {
        let index = HEADERS
            .iter()
            .position(|header| header == name)
            .unwrap_or_else(|| panic!("unknown fixture column {name}"));
        values[index] = (*value).to_string();
    }
    values
}

/// Writes the exact source layout: UTF-8 BOM, 23 semicolon-delimited columns.
fn csv(rows: &[Vec<String>]) -> Vec<u8> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(Vec::new());
    writer.write_record(HEADERS).unwrap();
    for values in rows {
        assert_eq!(values.len(), HEADERS.len());
        writer.write_record(values).unwrap();
    }
    let body = writer.into_inner().unwrap();
    let mut bytes = Vec::with_capacity(body.len() + '\u{feff}'.len_utf8());
    bytes.extend_from_slice("\u{feff}".as_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

fn fixture() -> Vec<u8> {
    csv(&[
        row(&[
            ("nr_pt", "1"),
            ("data_wpisu_do_rejestru", "2006-01-01"),
            ("nazwa_pt", "Orange Polska S.A."),
            ("nip", "5261040828"),
            ("forma_prawna", "spółka akcyjna"),
            ("kraj", "POLSKA"),
            ("wojewodztwo", "MAZOWIECKIE"),
            ("powiat", "m.st. Warszawa"),
            ("gmina", "Warszawa"),
            ("kod_pocztowy", "02-326"),
            ("miejscowosc", "Warszawa"),
            ("ulica", "al. Jerozolimskie"),
            ("nr_domu", "160"),
            ("dzialalnosci_uslugi", "Usługa A, Usługa B, Usługa C"),
            (
                "dzialalnosci_sieci",
                "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G), Sieć stacjonarna",
            ),
            ("obszar_dzialalnosci", "POLSKA"),
            ("adres_strony_www", "www.orange.pl"),
            ("data_wplywu_wniosku_o_wpis", "2005-12-01"),
            ("dzialalnosc_prawo_telekomunikacyjne", "TAK"),
        ]),
        row(&[
            ("nr_pt", "2"),
            ("data_wpisu_do_rejestru", "2010-05-05"),
            ("data_wykreslenia_z_rejestru", "2026-12-02"),
            ("nazwa_pt", "Petrotel Sp. z o.o."),
            ("nip", "1234567890"),
            ("forma_prawna", "spółka z ograniczoną odpowiedzialnością"),
            ("kraj", "POLSKA"),
            ("wojewodztwo", "DOLNOŚLĄSKIE"),
            ("dzialalnosci_uslugi", "Usługa D"),
            ("dzialalnosci_sieci", "Sieć stacjonarna"),
            ("adres_strony_www", "Nie posiada"),
            ("data_wplywu_wniosku_o_wpis", "2010-04-01"),
            ("dzialalnosc_prawo_telekomunikacyjne", "TAK"),
        ]),
        row(&[
            ("nr_pt", "3"),
            ("nazwa_pt", "COMPATEL LIMITED"),
            ("nip", "GB409741390"),
            ("forma_prawna", "limited company"),
            ("kraj", "WIELKA BRYTANIA"),
            ("wojewodztwo", "LONDYN"),
            ("dzialalnosci_uslugi", "Usługa E, Usługa F"),
            (
                "dzialalnosci_sieci",
                "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G)",
            ),
            ("obszar_dzialalnosci", "POLSKA"),
            ("adres_strony_www", "WWW.COMPATEL.COM"),
            ("data_wplywu_wniosku_o_wpis", "Wpis z urzędu"),
            ("dzialalnosc_prawo_telekomunikacyjne", "TAK"),
        ]),
    ])
}

#[test]
fn parses_bom_semicolon_csv_and_normalizes_operator_fields() {
    let operators = parse_csv(&fixture()).unwrap();
    assert_eq!(operators.len(), 3);

    let orange = &operators[0];
    assert_eq!(orange.external_id, "1");
    assert_eq!(orange.name, "Orange Polska S.A.");
    assert_eq!(orange.nip.as_deref(), Some("5261040828"));
    assert_eq!(orange.legal_form.as_deref(), Some("spółka akcyjna"));
    assert_eq!(orange.region.as_deref(), Some("MAZOWIECKIE"));
    assert_eq!(orange.status, "active");
    assert_eq!(orange.services, ["Usługa A", "Usługa B", "Usługa C"]);
    assert_eq!(
        orange.networks,
        [MOBILE_NETWORK, "Sieć stacjonarna"],
        "the standard mobile network must stay one token"
    );
    assert_eq!(orange.website.as_deref(), Some("https://www.orange.pl"));
    assert_eq!(
        orange.entry_date,
        Some(NaiveDate::from_ymd_opt(2006, 1, 1).unwrap())
    );
    assert_eq!(orange.removal_date, None);
    assert_eq!(orange.entry_mode, None);

    let raw = orange.raw.as_object().expect("raw object");
    assert_eq!(raw.len(), 23, "raw must keep all 23 source columns");
    assert_eq!(raw["nr_pt"], json!("1"));
    assert_eq!(raw["nazwa_pt"], json!("Orange Polska S.A."));
    assert_eq!(raw["data_wykreslenia_z_rejestru"], Value::Null);
    assert_eq!(raw["dzialalnosc_prawo_telekomunikacyjne"], json!("TAK"));

    let petrotel = &operators[1];
    assert_eq!(petrotel.external_id, "2");
    assert_eq!(petrotel.status, "removed");
    assert_eq!(
        petrotel.removal_date,
        Some(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap())
    );
    assert_eq!(petrotel.website, None, "\"Nie posiada\" means no website");

    let compatel = &operators[2];
    assert_eq!(compatel.external_id, "3");
    assert_eq!(compatel.nip.as_deref(), Some("GB409741390"));
    assert_eq!(compatel.region.as_deref(), Some("LONDYN"));
    assert_eq!(
        compatel.website.as_deref(),
        Some("https://WWW.COMPATEL.COM")
    );
    assert_eq!(compatel.entry_mode.as_deref(), Some("ex_officio"));
    assert_eq!(compatel.entry_date, None);
    assert_eq!(compatel.networks, [MOBILE_NETWORK]);
}

fn operator(external_id: &str, name: &str) -> Operator {
    Operator {
        external_id: external_id.to_string(),
        name: name.to_string(),
        nip: Some("5261040828".to_string()),
        legal_form: Some("spółka akcyjna".to_string()),
        region: Some("MAZOWIECKIE".to_string()),
        status: "active".to_string(),
        services: vec!["Usługa A".to_string()],
        networks: vec![MOBILE_NETWORK.to_string()],
        website: Some("https://www.orange.pl".to_string()),
        entry_date: NaiveDate::from_ymd_opt(2006, 1, 1),
        removal_date: None,
        entry_mode: None,
        raw: json!({"nr_pt": external_id, "nazwa_pt": name}),
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn upsert_is_idempotent_and_updates_operator_fields(pool: sqlx::PgPool) {
    let first = upsert(&pool, &[operator("1", "Old name")], Utc::now())
        .await
        .unwrap();
    assert_eq!(first.seen, 1);
    assert_eq!(first.changed, 1);

    let mut updated = operator("1", "Orange Polska S.A.");
    updated.nip = Some("2222222222".to_string());
    updated.status = "removed".to_string();
    updated.services = vec!["Usługa B".to_string(), "Usługa C".to_string()];
    updated.networks = vec![MOBILE_NETWORK.to_string(), "Sieć stacjonarna".to_string()];
    updated.removal_date = NaiveDate::from_ymd_opt(2026, 12, 2);
    updated.entry_mode = Some("ex_officio".to_string());
    updated.raw = json!({"nr_pt": "1", "nazwa_pt": "Orange Polska S.A."});

    let second = upsert(&pool, &[updated], Utc::now()).await.unwrap();
    assert_eq!(second.seen, 1);
    assert_eq!(second.changed, 1);

    let (
        count,
        name,
        nip,
        status,
        services,
        networks,
        entry_mode,
        removal_date,
        raw,
        license,
        attribution,
        confidence,
    ): (
        i64,
        String,
        Option<String>,
        String,
        Value,
        Value,
        Option<String>,
        Option<NaiveDate>,
        Value,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_operators
                  WHERE source = 'UKE_TELECOM_OPERATORS'),
                name, nip, status, services, networks, entry_mode, removal_date, raw,
                license, attribution, confidence
         FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(count, 1, "the register number is the conflict key");
    assert_eq!(name, "Orange Polska S.A.");
    assert_eq!(nip.as_deref(), Some("2222222222"));
    assert_eq!(status, "removed");
    assert_eq!(services, json!(["Usługa B", "Usługa C"]));
    assert_eq!(networks, json!([MOBILE_NETWORK, "Sieć stacjonarna"]));
    assert_eq!(entry_mode.as_deref(), Some("ex_officio"));
    assert_eq!(removal_date, NaiveDate::from_ymd_opt(2026, 12, 2));
    assert_eq!(raw["nazwa_pt"], json!("Orange Polska S.A."));
    assert_eq!(license, "CC0 1.0");
    assert_eq!(attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(confidence, "HIGH");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_keeps_rows_missing_from_a_new_snapshot(pool: sqlx::PgPool) {
    upsert(
        &pool,
        &[
            operator("1", "Orange Polska S.A."),
            operator("2", "Petrotel"),
        ],
        Utc::now(),
    )
    .await
    .unwrap();

    let stats = upsert(&pool, &[operator("1", "Orange Polska S.A.")], Utc::now())
        .await
        .unwrap();
    assert_eq!(stats.seen, 1);

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT external_id, status FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "the adapter must never prune operators");
    assert_eq!(rows[1].0, "2");
}
