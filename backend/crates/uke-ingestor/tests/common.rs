//! Tests for CSV/XLSX/PDF source helpers.

use chrono::NaiveDate;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use uke_ingestor::common::{
    Cell, read_csv_table, read_xlsx_sheet, read_xlsx_sheet_named, read_xlsx_sheets,
    read_xlsx_table, read_xlsx_table_named,
};
use uke_ingestor::error::IngestError;
use uke_ingestor::pdf::{PdfLimits, extract_text, parse_text};

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

#[test]
fn decodes_utf8_bom_semicolon_csv() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice("Nazwa;Miejscowość\nŁódź;Kraków\n".as_bytes());

    let table = read_csv_table(&bytes).unwrap();

    assert_eq!(table.headers, vec!["Nazwa", "Miejscowość"]);
    assert_eq!(table.rows, vec![vec!["Łódź", "Kraków"]]);
}

#[test]
fn decodes_cp1250_csv() {
    let (encoded, _, had_errors) =
        encoding_rs::WINDOWS_1250.encode("Nazwa;Miejscowość\nŁódź;Kraków\n");
    assert!(!had_errors);

    let table = read_csv_table(&encoded).unwrap();

    assert_eq!(table.headers, vec!["Nazwa", "Miejscowość"]);
    assert_eq!(table.rows[0][0], "Łódź");
    assert_eq!(table.rows[0][1], "Kraków");
}

#[test]
fn reads_comma_delimited_csv() {
    let table = read_csv_table(b"a,b,c\n1,2,3\n").unwrap();

    assert_eq!(table.headers, vec!["a", "b", "c"]);
    assert_eq!(table.rows, vec![vec!["1", "2", "3"]]);
}

#[test]
fn rejects_unknown_delimiter() {
    let error = read_csv_table(b"a\tb\n1\t2\n").unwrap_err();

    assert!(matches!(error, IngestError::Parse(message) if message.contains("delimiter")));
}

#[test]
fn reads_xlsx_table_with_normalized_headers() {
    let bytes = build_xlsx();

    let table = read_xlsx_table(&bytes).unwrap();

    assert_eq!(
        table.headers,
        vec!["nazwa stacji", "data ważności", "liczba"]
    );
    assert_eq!(table.rows.len(), 2);

    let first = &table.rows[0];
    assert_eq!(first["nazwa stacji"].as_string().as_deref(), Some("Łódź"));
    assert_eq!(first["liczba"].as_f64(), Some(12.5));
    assert_eq!(first["data ważności"].as_date(), Some(date(2026, 10, 26)));

    let second = &table.rows[1];
    assert_eq!(
        second["nazwa stacji"].as_string().as_deref(),
        Some("Kraków")
    );
    assert_eq!(second["liczba"].as_f64(), Some(7.0));
    assert_eq!(second["data ważności"].as_date(), Some(date(2027, 1, 1)));
}

#[test]
fn reads_raw_xlsx_rows_and_named_sheets() {
    let bytes = build_xlsx();

    let rows = read_xlsx_sheet(&bytes).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][0].as_string().as_deref(), Some("Nazwa stacji"));
    assert_eq!(rows[2][0].as_string().as_deref(), Some("Kraków"));

    assert_eq!(read_xlsx_sheet_named(&bytes, "Sheet1").unwrap().len(), 3);
    assert!(read_xlsx_sheet_named(&bytes, "Missing").is_err());

    let sheets = read_xlsx_sheets(&bytes).unwrap();
    assert_eq!(sheets.len(), 1);
    assert_eq!(sheets[0].0, "Sheet1");
    assert_eq!(sheets[0].1.len(), 3);

    let table = read_xlsx_table_named(&bytes, "Sheet1").unwrap();
    assert_eq!(table.rows.len(), 2);
}

#[test]
fn cell_parses_numbers_with_comma_or_dot() {
    assert_eq!(Cell::from("12,5").as_f64(), Some(12.5));
    assert_eq!(Cell::from("12.5").as_f64(), Some(12.5));
    assert_eq!(Cell::from("1 234,50").as_f64(), Some(1234.5));
    assert_eq!(Cell::from("").as_f64(), None);

    assert!(Cell::from("   ").is_blank());
    assert!(!Cell::from("x").is_blank());
}

#[test]
fn parse_text_cleans_pdftotext_output() {
    let fixture = include_str!("fixtures/pdf/sample_layout.txt");
    assert_eq!(
        parse_text(fixture),
        vec![
            "Wykaz pozwoleń radiowych",
            "Stacja  21,4622  50,3222",
            "Strona 1",
        ]
    );

    assert_eq!(
        parse_text("pierwsza\u{000c}druga\n\n  trzecia  \n"),
        vec!["pierwsza", "druga", "  trzecia"]
    );
}

#[test]
#[ignore = "requires pdftotext from poppler-utils"]
fn extracts_text_with_pdftotext() {
    let text = extract_text(&minimal_pdf(), &PdfLimits::default()).unwrap();

    assert!(text.contains("Hello UKE"), "unexpected text: {text:?}");
}

#[test]
fn pdf_rejects_input_over_limit() {
    let limits = PdfLimits {
        max_input_bytes: 10,
        ..PdfLimits::default()
    };

    let error = extract_text(b"0123456789a", &limits).expect_err("input over the limit must fail");

    assert!(matches!(error, IngestError::Pdf(message) if message.contains("limit")));
}

#[test]
fn malformed_cfb_returns_error_not_panic() {
    // Truncated OLE2/CFB header: calamine must reject it without panicking.
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend_from_slice(&[0u8; 504]);

    let result = std::panic::catch_unwind(|| read_xlsx_sheet(&bytes));

    let parsed = result.expect("malformed CFB must not panic");
    assert!(parsed.is_err(), "malformed CFB must return an error");
}

#[test]
fn malformed_xlsx_returns_error_not_panic() {
    let bytes = b"PK\x03\x04this is not a valid xlsx package";

    let result = std::panic::catch_unwind(|| read_xlsx_sheet(bytes));

    let parsed = result.expect("malformed XLSX must not panic");
    assert!(parsed.is_err(), "malformed XLSX must return an error");
}

fn build_xlsx() -> Vec<u8> {
    let mut workbook = Workbook::new();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    let sheet = workbook.add_worksheet();

    sheet.write_string(0, 0, "Nazwa stacji").unwrap();
    sheet.write_string(0, 1, "Data\nważności").unwrap();
    sheet.write_string(0, 2, "Liczba").unwrap();

    sheet.write_string(1, 0, "Łódź").unwrap();
    sheet
        .write_datetime_with_format(
            1,
            1,
            ExcelDateTime::from_ymd(2026, 10, 26).unwrap(),
            &date_format,
        )
        .unwrap();
    sheet.write_number(1, 2, 12.5).unwrap();

    sheet.write_string(2, 0, "Kraków").unwrap();
    sheet
        .write_datetime_with_format(
            2,
            1,
            ExcelDateTime::from_ymd(2027, 1, 1).unwrap(),
            &date_format,
        )
        .unwrap();
    sheet.write_number(2, 2, 7.0).unwrap();

    workbook.save_to_buffer().unwrap()
}

/// Builds a minimal single-page PDF containing the text `Hello UKE`.
fn minimal_pdf() -> Vec<u8> {
    let content = "BT /F1 24 Tf 20 100 Td (Hello UKE) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] \
         /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            content.len(),
            content
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{}\nendobj\n", index + 1, object));
    }

    let xref_offset = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    ));

    pdf.into_bytes()
}
