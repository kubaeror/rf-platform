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
#[cfg(unix)]
fn pdf_accepts_input_exactly_at_limit() {
    with_fake_pdftotext("#!/bin/sh\nprintf 'ok\\n'\n", || {
        let input = b"0123456789a";
        let limits = PdfLimits {
            max_input_bytes: input.len() as u64,
            ..PdfLimits::default()
        };

        let text = extract_text(input, &limits).expect("input exactly at the limit must succeed");

        assert_eq!(text, "ok\n");
    });
}

#[test]
#[cfg(unix)]
fn pdf_accepts_output_exactly_at_limit() {
    with_fake_pdftotext("#!/bin/sh\nprintf '%128s' '' | tr ' ' 'x'\n", || {
        let limits = PdfLimits {
            max_output_bytes: 128,
            ..PdfLimits::default()
        };

        let text = extract_text(b"%PDF-1.4 fake", &limits)
            .expect("output exactly at the limit must succeed");

        assert_eq!(text.len(), 128);
    });
}

#[test]
#[cfg(unix)]
fn pdf_uses_configured_temp_dir() {
    let directory = tempfile::tempdir().expect("temp directory");
    let temp_dir = directory.path().join("nested/pdf-scratch");

    with_fake_pdftotext("#!/bin/sh\nprintf 'ok\\n'\n", || {
        let limits = PdfLimits {
            temp_dir: temp_dir.clone(),
            ..PdfLimits::default()
        };

        extract_text(b"%PDF-1.4 fake", &limits).expect("fake pdftotext succeeds");
    });

    assert!(
        temp_dir.is_dir(),
        "PDF extraction did not create and use {temp_dir:?}"
    );
}

#[test]
#[cfg(unix)]
fn pdf_rejects_output_over_limit() {
    with_fake_pdftotext("#!/bin/sh\nprintf '%1024s' '' | tr ' ' 'x'\n", || {
        let limits = PdfLimits {
            max_output_bytes: 128,
            ..PdfLimits::default()
        };

        let error =
            extract_text(b"%PDF-1.4 fake", &limits).expect_err("output over the limit must fail");

        assert!(
            matches!(error, IngestError::Pdf(message) if message.contains("output") && message.contains("limit"))
        );
    });
}

#[test]
#[cfg(unix)]
fn pdf_maps_timeout_exit_to_error() {
    with_fake_pdftotext("#!/bin/sh\nexit 124\n", || {
        let error = extract_text(b"%PDF-1.4 fake", &PdfLimits::default())
            .expect_err("a timed-out run must fail");

        assert!(matches!(error, IngestError::Pdf(message) if message == "pdftotext timed out"));
    });
}

/// Runs `test` with a fake `pdftotext` first on `PATH`.
///
/// PDF extraction resolves `pdftotext` at spawn time, so this is the only way
/// to exercise output-cap and timeout handling without Poppler installed. The
/// lock serializes tests that mutate the process environment, and the guard
/// restores `PATH` even if the test panics.
#[cfg(unix)]
fn with_fake_pdftotext(script: &str, test: impl FnOnce()) {
    use std::os::unix::fs::PermissionsExt;

    static PATH_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct RestorePath(Option<std::ffi::OsString>);
    impl Drop for RestorePath {
        fn drop(&mut self) {
            // SAFETY: PATH is only mutated while holding PATH_LOCK.
            unsafe {
                match &self.0 {
                    Some(value) => std::env::set_var("PATH", value),
                    None => std::env::remove_var("PATH"),
                }
            }
        }
    }

    let _guard = PATH_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("fake pdftotext directory");
    let binary = directory.path().join("pdftotext");
    std::fs::write(&binary, script).expect("write fake pdftotext");
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
        .expect("make fake pdftotext executable");

    let original_path = std::env::var_os("PATH");
    let mut paths = vec![directory.path().to_path_buf()];
    if let Some(existing) = &original_path {
        paths.extend(std::env::split_paths(existing));
    }
    let joined = std::env::join_paths(paths).expect("join PATH");

    // SAFETY: see the lock and RestorePath rationale above.
    unsafe { std::env::set_var("PATH", joined) };
    let _restore = RestorePath(original_path);

    test();
}

#[test]
fn malformed_cfb_returns_error_not_panic() {
    // Regression test for RUSTSEC-2026-0436 (fixed in calamine 0.38.0).
    //
    // This calls the CFB/XLS parser directly instead of auto-detection, so the
    // fixture cannot be rejected while sniffing the file format. The payload
    // has a structurally valid CFB header (512-byte sectors, 64-byte mini
    // sectors, one FAT sector) whose directory chain ends in a 64-byte partial
    // sector. calamine 0.37.0 passed that short chunk to
    // `Directory::from_slice`, which indexes `buf[116..120]` and panics. 0.38.0
    // filters non-128-byte directory chunks and returns `EmptyRootDir` instead.
    let bytes = malformed_short_directory_cfb();
    assert_eq!(
        &bytes[..8],
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
        "fixture must carry the CFB signature"
    );

    let result = std::panic::catch_unwind(|| {
        calamine::open_workbook_from_rs::<calamine::Xls<_>, _>(std::io::Cursor::new(&bytes))
    });

    let parsed = result.expect("malformed CFB must not panic");
    assert!(parsed.is_err(), "malformed CFB must return an error");
}

#[test]
fn malformed_cfb_difat_cycle_returns_error_not_panic() {
    // Second regression path in RUSTSEC-2026-0436: a self-referential DIFAT
    // chain made the 0.37.0 loader grow its DIFAT vector without bound (OOM).
    // 0.38.0 bounds the chain to the number of sectors in the file and returns
    // `SectorBeyondEof`.
    let bytes = malformed_difat_cycle_cfb();
    assert_eq!(
        &bytes[..8],
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
        "fixture must carry the CFB signature"
    );

    let result = std::panic::catch_unwind(|| {
        calamine::open_workbook_from_rs::<calamine::Xls<_>, _>(std::io::Cursor::new(&bytes))
    });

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

const CFB_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const CFB_ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const CFB_FREESECT: u32 = 0xFFFF_FFFF;

/// Builds a valid 512-byte CFB header with one FAT sector and the given
/// directory/DIFAT pointers. The caller appends the sector data.
fn cfb_header(fat_sectors: u32, first_directory_sector: u32, first_difat_sector: u32) -> [u8; 512] {
    let mut header = [0u8; 512];
    header[..8].copy_from_slice(&CFB_SIGNATURE);
    header[24..26].copy_from_slice(&0x003Eu16.to_le_bytes()); // minor version
    header[26..28].copy_from_slice(&3u16.to_le_bytes()); // major version
    header[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes()); // little-endian
    header[30..32].copy_from_slice(&9u16.to_le_bytes()); // 2^9 = 512-byte sectors
    header[32..34].copy_from_slice(&6u16.to_le_bytes()); // 2^6 = 64-byte mini sectors
    header[40..44].copy_from_slice(&0u32.to_le_bytes()); // directory sector count
    header[44..48].copy_from_slice(&fat_sectors.to_le_bytes());
    header[48..52].copy_from_slice(&first_directory_sector.to_le_bytes());
    header[56..60].copy_from_slice(&4096u32.to_le_bytes()); // mini stream cutoff
    header[60..64].copy_from_slice(&CFB_ENDOFCHAIN.to_le_bytes()); // no mini FAT
    header[64..68].copy_from_slice(&0u32.to_le_bytes()); // mini FAT sector count
    header[68..72].copy_from_slice(&first_difat_sector.to_le_bytes());
    header[72..76].copy_from_slice(&0u32.to_le_bytes()); // DIFAT sector count
    header
}

/// Fills the header's 109-entry DIFAT array with free sectors.
fn cfb_free_difat(header: &mut [u8; 512]) {
    for entry in header[76..512].as_chunks_mut::<4>().0 {
        *entry = CFB_FREESECT.to_le_bytes();
    }
}

/// Writes a FAT sector where `entry[0]` and `entry[1]` end their chains.
fn cfb_fat_sector() -> Vec<u8> {
    let mut entries = [CFB_FREESECT; 128];
    entries[0] = CFB_ENDOFCHAIN; // the FAT sector itself (not part of a chain)
    entries[1] = CFB_ENDOFCHAIN; // the directory sector
    entries
        .iter()
        .flat_map(|entry| entry.to_le_bytes())
        .collect()
}

/// CFB file whose directory chain ends in a 64-byte partial sector.
///
/// Sector 0 is the FAT and sector 1 is the directory. Only 64 bytes of sector
/// 1 exist, so the directory chain is not a multiple of the 128-byte entry
/// size. That is the short-chunk panic path in RUSTSEC-2026-0436.
fn malformed_short_directory_cfb() -> Vec<u8> {
    let mut header = cfb_header(1, 1, CFB_ENDOFCHAIN);
    cfb_free_difat(&mut header);
    // The first DIFAT entry points at the FAT in sector 0.
    header[76..80].copy_from_slice(&0u32.to_le_bytes());

    let mut bytes = Vec::with_capacity(512 + 512 + 64);
    bytes.extend_from_slice(&header);
    bytes.extend_from_slice(&cfb_fat_sector());
    bytes.extend_from_slice(&[0u8; 64]); // partial directory sector
    bytes
}

/// CFB file whose DIFAT sector points back at itself.
///
/// The last DIFAT entry in sector 0 is `0`, so reading the chain always pops
/// sector 0 again. calamine 0.37.0 grew the DIFAT vector until OOM; 0.38.0
/// stops after `maxid + 1` iterations with `SectorBeyondEof`.
fn malformed_difat_cycle_cfb() -> Vec<u8> {
    let mut header = cfb_header(0, CFB_ENDOFCHAIN, 0);
    cfb_free_difat(&mut header);

    let mut difat_sector = vec![CFB_FREESECT.to_le_bytes(); 128].concat();
    let last = difat_sector.len() - 4;
    difat_sector[last..].copy_from_slice(&0u32.to_le_bytes()); // self-reference

    let mut bytes = Vec::with_capacity(512 + 512);
    bytes.extend_from_slice(&header);
    bytes.extend_from_slice(&difat_sector);
    bytes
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
